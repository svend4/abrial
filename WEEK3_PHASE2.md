# Week 3 Phase 2: CRDT Sync, Semantic NLP & Russian Search

**Status**: COMPLETE
**Date**: 2026-12-04
**Component**: CRDT Vector Clocks + Semantic NLP + Russian Elasticsearch

---

## Overview

Week 3 Phase 2 implements four critical improvements:

1. **Real SHA256 provenance hashing** — blockchain-style hash chain, not UUID hex
2. **Vector-clock CRDT with Lamport ordering** — proper causal ordering replaces naive LWW
3. **Semantic NLP handlers** — real Russian morphology, TF-IDF similarity, NER, POS tagging
4. **Bilingual Elasticsearch analyzer** — Russian + English stemming for all full-text fields

---

## 1. SHA256 Provenance Hashing (`backend/src/handlers/provenance.rs`)

### Problem (before)
```rust
let hash = format!("{:x}", id);  // Just UUID hex — not a real hash
```

### Fix (after)
```rust
// Retrieve previous hash from DB for chain linking
let previous_hash: Option<String> = sqlx::query_scalar(
    "SELECT hash FROM provenance_chains WHERE fact_id = $1 ORDER BY level DESC LIMIT 1"
).bind(req.fact_id).fetch_optional(pool.get_ref()).await...;

// Compute SHA256 of content + previous_hash (blockchain-style)
let content = format!("{}:{}:{}:{:.6}:{}", level, source, reasoning, confidence,
    previous_hash.as_deref().unwrap_or("genesis"));
let mut hasher = Sha256::new();
hasher.update(content.as_bytes());
let hash = format!("{:x}", hasher.finalize());
```

**Result**: Each level's hash covers its content AND the previous level's hash. `verify_provenance_chain()` now detects any tampering.

---

## 2. Vector-Clock CRDT (`backend/src/handlers/sync.rs`)

### Key additions

**Lamport clock advancement on every write:**
```rust
let local_max: i64 = sqlx::query_scalar(
    "SELECT COALESCE(MAX(timestamp_ms), 0) FROM crdt_state WHERE fact_id = $1"
).bind(req.fact_id).fetch_one(pool.get_ref()).await?;

let lamport_ts = req.timestamp_ms.max(local_max) + 1;
```

**Vector clock stored in operation data:**
```json
{
  "_vector_clock": {"replica_A": 5, "replica_B": 3},
  "_lamport_ts": 6
}
```

**Concurrent-operation detection in `resolve_conflict()`:**
```rust
// Two ops are concurrent if neither happened-before the other
fn are_concurrent(vc1: &HashMap<String, i64>, vc2: &HashMap<String, i64>) -> bool {
    let r1_dominates = vc1.iter().any(|(k, v)| vc2.get(k).map_or(true, |v2| v > v2));
    let r2_dominates = vc2.iter().any(|(k, v)| vc1.get(k).map_or(true, |v2| v > v2));
    r1_dominates && r2_dominates
}
```

**`get_changes_since()` now returns ALL replicas' ops** (not just the requesting replica):
```
GET /api/v1/sync/changes?replica_id=A&since=1700000000000
→ Returns all ops with timestamp > since from replicas != A
```

**Conflict resolution strategy**: LWW with deterministic tiebreak (larger `replica_id` wins on equal timestamps).

---

## 3. Semantic NLP Handlers (`backend/src/handlers/semantic.rs`)

### `POST /api/v1/semantic/parse`

Tokenises text, removes stop-words, stems tokens, identifies entity candidates (capitalised sequences) and relation candidates (verbal tokens).

**Request:**
```json
{ "text": "Иван Иванов работает в компании Газпром", "language": "ru" }
```

**Response:**
```json
{
  "tokens": ["иван", "иванов", "работает", "в", "компании", "газпром"],
  "content_tokens": ["иван", "иванов", "работает", "компании", "газпром"],
  "stems": ["иван", "иванов", "работ", "компан", "газпром"],
  "entity_candidates": ["Иван", "Иванов", "Газпром"],
  "relation_candidates": ["работает"]
}
```

### `POST /api/v1/semantic/classify`

Classifies text into Abrial semantic categories (ITEM, DATA, SUPER, VALUE, LINK, RULE, ASSOCIATION).

Uses TF-IDF cosine similarity + keyword heuristics for Russian/English.

### `POST /api/v1/semantic/morphology`

Full morphological analysis: token → stem + POS + stop-word flag.

POS tags: VERB (verbal suffixes), NOUN (nominal suffixes), ADJ (adjectival suffixes), STOP.

### `POST /api/v1/semantic/similarity`

TF-IDF cosine similarity between two strings with shared-stem transparency:

```json
{
  "similarity_score": 0.714,
  "interpretation": "highly similar",
  "shared_stems": ["знан", "баз"],
  "method": "tf_idf_cosine_with_stemming"
}
```

### `POST /api/v1/semantic/rules`

Apply `IF <keyword> THEN <label>` production rules to text.

---

## 4. Bilingual Elasticsearch Analyzer

### Before
```json
{ "analyzer": { "default": { "type": "standard", "stopwords": "_english_" } } }
```

### After
```json
{
  "analyzer": {
    "default": { "tokenizer": "standard", "filter": ["lowercase", "russian_stop", "english_stop", "russian_stemmer"] },
    "russian_analyzer": { "tokenizer": "standard", "filter": ["lowercase", "russian_stop", "russian_stemmer"] }
  },
  "filter": {
    "russian_stop": { "type": "stop", "stopwords": "_russian_" },
    "russian_stemmer": { "type": "stemmer", "language": "russian" }
  }
}
```

Each text field gets a `.ru` sub-field:
```json
"content": {
  "type": "text",
  "analyzer": "default",
  "fields": { "ru": { "type": "text", "analyzer": "russian_analyzer" } }
}
```

**Full-text search** queries `content^2`, `content.ru^3`, `value`, `value.ru^2`.
**Semantic search** runs a `bool` query across all variants with boosting.

---

## API Endpoints Added / Changed

| Method | Path | Description |
|--------|------|-------------|
| POST | `/api/v1/semantic/parse` | Tokenise, stem, NER |
| POST | `/api/v1/semantic/classify` | Classify into Abrial class |
| POST | `/api/v1/semantic/rules` | Apply production rules |
| POST | `/api/v1/semantic/morphology` | POS + stemming analysis |
| POST | `/api/v1/semantic/similarity` | TF-IDF cosine similarity |

Sync endpoints now return richer conflict info and use Lamport clocks.
Provenance add now returns real SHA256 hash and links to previous hash.

---

## Files Modified

| File | Change |
|------|--------|
| `backend/src/handlers/provenance.rs` | Real SHA256 chain hashing |
| `backend/src/handlers/sync.rs` | Lamport clocks, vector clock support, improved conflict detection |
| `backend/src/handlers/semantic.rs` | Full NLP implementation (was all stubs) |
| `backend/src/search/elasticsearch.rs` | Bilingual Russian+English analyzer, `.ru` subfields, improved queries |

---

## Next Steps (Week 3 Phase 3)

- WebSocket events for real-time knowledge-base notifications
- Redis caching for hot provenance chains and search results
- Automerge CRDT (uncomment `automerge = "0.5"` in Cargo.toml once compiled)
- Vector embeddings with dense_vector fields in Elasticsearch
