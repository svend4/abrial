//! Stage 14C: Zero-dependency Real Document Ingestion (`.md`, `.txt`, `.csv`, `.json`)
//! with deterministic `SourceAnchor` extraction, `Anchor Impact` drift detection,
//! and portable Ed25519-signed Domain Cartridge Packs (`abrial-cartridge-v1`).
//!
//! Epistemic invariant (Stage 10 & 11):
//! Automated ingestion NEVER marks extracted relations as `applicable` or `human_verified`.
//! - In `IngestMode::DraftL2`, candidates are planted strictly into Stage 12 `L2` as
//!   `ActorKind::Machine` Drafts requiring independent Human Guardian `ACCEPT`.
//! - In `IngestMode::AssertDirect`, materialized facts carry `epistemic_status = "mentioned"`
//!   alongside cryptographic `SourceAnchor(file, anchor, version, content_hash)` provenance.

use crate::ddl::{export_ddl, load_ddl};
use crate::ed25519::Ed25519Keypair;
use crate::error::{AbrialError, AbrialResult};
use crate::json::{json_opt_str, json_str, parse_json, JsonValue};
use crate::matrix_graph::MatrixGraphFilter;
use crate::rules::TestSuiteReport;
use crate::sha256::sha256_hex;
use crate::storage::Network;
use crate::trust::ActorKind;
use std::collections::{BTreeMap, HashMap};

/// Supported input document formats for deterministic ingestion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentFormat {
    Auto,
    Markdown,
    Text,
    Csv,
    Json,
}

impl DocumentFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Markdown => "markdown",
            Self::Text => "text",
            Self::Csv => "csv",
            Self::Json => "json",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "auto" => Some(Self::Auto),
            "md" | "markdown" => Some(Self::Markdown),
            "txt" | "text" | "plain" => Some(Self::Text),
            "csv" | "tsv" => Some(Self::Csv),
            "json" => Some(Self::Json),
            _ => None,
        }
    }

    pub fn resolve(self, filename: &str, content: &str) -> Self {
        if self != Self::Auto {
            return self;
        }
        let lower = filename.trim().to_ascii_lowercase();
        if lower.ends_with(".md") || lower.ends_with(".markdown") {
            return Self::Markdown;
        }
        if lower.ends_with(".csv") || lower.ends_with(".tsv") {
            return Self::Csv;
        }
        if lower.ends_with(".json") {
            return Self::Json;
        }
        if lower.ends_with(".txt") || lower.ends_with(".log") {
            return Self::Text;
        }
        let trimmed = content.trim();
        if trimmed.starts_with('[') || trimmed.starts_with('{') {
            return Self::Json;
        }
        if trimmed.lines().any(|l| l.trim_start().starts_with('#')) {
            return Self::Markdown;
        }
        Self::Text
    }
}

/// Target destination for ingested document facts/anchors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IngestMode {
    /// Plants extracted candidates strictly into Stage 12 `L2` Draft Matrix as `ActorKind::Machine`.
    DraftL2,
    /// Materializes `DocSection` / `DocEntity` / `Mentions` (`status="mentioned"`) + `SourceAnchor` directly.
    AssertDirect,
}

impl IngestMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DraftL2 => "draft_l2",
            Self::AssertDirect => "assert_direct",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "l2" | "draft" | "draft_l2" => Some(Self::DraftL2),
            "direct" | "assert" | "assert_direct" => Some(Self::AssertDirect),
            _ => None,
        }
    }
}

/// Request payload for `Network::ingest_document`.
#[derive(Debug, Clone)]
pub struct DocumentIngestRequest {
    pub filename: String,
    pub format: DocumentFormat,
    pub content: String,
    pub version: String,
    pub mode: IngestMode,
    pub actor_id: String,
    pub check_anchor_impact: bool,
    pub timestamp: u64,
    pub max_candidates: usize,
}

impl Default for DocumentIngestRequest {
    fn default() -> Self {
        Self {
            filename: "document.md".to_string(),
            format: DocumentFormat::Auto,
            content: String::new(),
            version: "v1".to_string(),
            mode: IngestMode::DraftL2,
            actor_id: "doc_ingestor".to_string(),
            check_anchor_impact: true,
            timestamp: 0,
            max_candidates: 40,
        }
    }
}

/// One deterministic anchored chunk extracted from a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IngestedSection {
    pub anchor: String,
    pub heading: String,
    pub line_start: usize,
    pub line_end: usize,
    pub content_hash: String,
    pub excerpt: String,
    pub mentions: Vec<String>,
}

/// One extracted candidate relation ready for `L2` Draft Matrix or `mentioned` direct assertion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedCandidate {
    pub row_label: String,
    pub col_label: String,
    pub relation: String,
    pub anchor: String,
    pub content_hash: String,
    pub candidate_ddl: String,
    pub note: String,
}

/// Records an existing `SourceAnchor` whose hash changed on document re-ingestion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedAnchorInfo {
    pub file: String,
    pub anchor: String,
    pub old_hash: String,
    pub new_hash: String,
    pub affected_direct_count: usize,
    pub affected_derived_count: usize,
    pub marked_stale_count: usize,
}

/// Full report returned by `Network::ingest_document`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentIngestReport {
    pub filename: String,
    pub detected_format: DocumentFormat,
    pub version: String,
    pub mode: IngestMode,
    pub document_sha256: String,
    pub sections: Vec<IngestedSection>,
    pub candidates: Vec<ExtractedCandidate>,
    pub planted_l2_cell_ids: Vec<String>,
    pub asserted_facts_count: usize,
    pub changed_anchors: Vec<ChangedAnchorInfo>,
    pub total_marked_stale: usize,
    pub warnings: Vec<String>,
}

fn sanitize_abrial_ident(raw: &str, prefix: &str) -> String {
    let mut out = String::new();
    let mut prev_underscore = false;
    for ch in raw.chars() {
        if ch.is_alphanumeric() {
            out.push(ch);
            prev_underscore = false;
        } else if !prev_underscore && !out.is_empty() {
            out.push('_');
            prev_underscore = true;
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    let base = if trimmed.is_empty() {
        prefix.to_string()
    } else if trimmed.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("{prefix}_{trimmed}")
    } else {
        trimmed
    };
    base.chars().take(48).collect()
}

fn escape_abrial_str(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\r', " ")
        .replace('\n', " ")
}

fn slugify_anchor(raw: &str, fallback: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in raw.trim().to_lowercase().chars() {
        if ch.is_alphanumeric() {
            slug.push(ch);
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    let cleaned = slug.trim_matches('-').to_string();
    if cleaned.is_empty() {
        fallback.to_string()
    } else {
        cleaned.chars().take(48).collect()
    }
}

/// Extracts norm/requirement/code tokens from prose (e.g., `§ 78`, `REQ-01`, `API_Auth`, `` `Symbol` ``).
fn extract_inline_mentions(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut push_unique = |tok: String| {
        let cleaned = tok.trim().to_string();
        if cleaned.len() >= 2 && !out.iter().any(|x| x == &cleaned) && out.len() < 12 {
            out.push(cleaned);
        }
    };

    // 1. Inline backtick code spans (`SymbolName`)
    let mut rest = text;
    while let Some(start) = rest.find('`') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('`') else {
            break;
        };
        let inner = after[..end].trim();
        if !inner.is_empty() && inner.len() <= 40 && !inner.contains(' ') {
            push_unique(inner.to_string());
        }
        rest = &after[end + 1..];
    }

    // 2. Statutory paragraphs (§ 78 SGB IX / §29) and uppercase requirement/component IDs (REQ-01, COMP_A)
    let words: Vec<&str> = text.split_whitespace().collect();
    for i in 0..words.len() {
        let w = words[i].trim_matches(|c: char| ",.;:()[]{}\"'!?".contains(c));
        if w == "§" || w == "§§" {
            if let Some(next) = words.get(i + 1) {
                let num = next.trim_matches(|c: char| ",.;:()[]{}\"'!?".contains(c));
                if num.chars().any(|c| c.is_ascii_digit()) {
                    let mut label = format!("Sec_{num}");
                    if let Some(law) = words.get(i + 2) {
                        let lw = law.trim_matches(|c: char| ",.;:()[]{}\"'!?".contains(c));
                        if lw.len() >= 2
                            && lw.chars().all(|c| c.is_ascii_alphanumeric())
                            && lw.chars().any(|c| c.is_ascii_uppercase())
                        {
                            label = format!("{lw}_{label}");
                        }
                    }
                    push_unique(label);
                }
            }
        } else if (w.contains('-') || w.contains('_'))
            && w.len() >= 3
            && w.len() <= 36
            && w.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            && w.chars().next().is_some_and(|c| c.is_ascii_uppercase())
            && w.chars().any(|c| c.is_ascii_digit() || c == '_')
        {
            push_unique(w.to_string());
        }
    }
    out
}

fn parse_csv_line(line: &str, delim: char) -> Vec<String> {
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cur.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                cur.push(ch);
            }
        } else if ch == '"' {
            in_quotes = true;
        } else if ch == delim {
            cells.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    cells.push(cur.trim().to_string());
    cells
}

fn detect_csv_delimiter(first_line: &str) -> char {
    let tabs = first_line.matches('\t').count();
    let semis = first_line.matches(';').count();
    let commas = first_line.matches(',').count();
    if tabs > commas && tabs >= semis {
        '\t'
    } else if semis > commas {
        ';'
    } else {
        ','
    }
}

fn ingest_markdown(
    filename: &str,
    version: &str,
    content: &str,
    max_candidates: usize,
) -> (Vec<IngestedSection>, Vec<ExtractedCandidate>, Vec<String>) {
    let mut sections = Vec::new();
    let mut candidates = Vec::new();
    let warnings = Vec::new();

    let lines: Vec<&str> = content.lines().collect();
    let mut cur_heading = filename.to_string();
    let mut cur_start = 1usize;
    let mut cur_lines: Vec<&str> = Vec::new();
    let mut anchor_counts: HashMap<String, usize> = HashMap::new();

    let flush_section = |heading: &str,
                         start: usize,
                         end: usize,
                         buf: &[&str],
                         sections: &mut Vec<IngestedSection>,
                         candidates: &mut Vec<ExtractedCandidate>,
                         anchor_counts: &mut HashMap<String, usize>| {
        let body = buf.join("\n").trim().to_string();
        if body.is_empty() && sections.is_empty() && heading == filename {
            return;
        }
        let base_slug = slugify_anchor(heading, &format!("sec-l{start}"));
        let cnt = anchor_counts.entry(base_slug.clone()).or_insert(0);
        *cnt += 1;
        let anchor = if *cnt == 1 {
            format!("#{base_slug}")
        } else {
            format!("#{base_slug}-{}", *cnt)
        };
        let hash_input = format!("{heading}\n{body}");
        let content_hash = sha256_hex(hash_input.as_bytes());
        let excerpt: String = body.chars().take(160).collect();
        let mentions = extract_inline_mentions(&hash_input);
        let sec_ident = sanitize_abrial_ident(&format!("Sec_{base_slug}"), "Sec");

        // Extract Markdown pipe-table rows (`| A | B | ... |`) if present.
        let mut table_headers: Option<Vec<String>> = None;
        for (line_idx, raw_line) in buf.iter().enumerate() {
            let trimmed = raw_line.trim();
            if !(trimmed.starts_with('|') && trimmed.ends_with('|')) {
                table_headers = None;
                continue;
            }
            let cols: Vec<String> = trimmed
                .trim_matches('|')
                .split('|')
                .map(|s| s.trim().to_string())
                .collect();
            if cols.len() < 2 {
                continue;
            }
            if cols
                .iter()
                .all(|c| !c.is_empty() && c.chars().all(|ch| ch == '-' || ch == ':' || ch == ' '))
            {
                continue;
            }
            if table_headers.is_none() {
                table_headers = Some(cols);
                continue;
            }
            if candidates.len() >= max_candidates {
                continue;
            }
            let row_obj = sanitize_abrial_ident(&cols[0], "Row");
            let col_obj = sanitize_abrial_ident(&cols[1], "Col");
            let ctx = cols.get(2).cloned().unwrap_or_else(|| heading.to_string());
            let row_anchor = format!("{anchor}:row-{}", line_idx + 1);
            let row_hash = sha256_hex(trimmed.as_bytes());
            let ddl = format!(
                "{row_obj}:DocSection\n{col_obj}:DocEntity\nMentions({row_obj}, {col_obj}, \"{}\", \"{}\", \"mentioned\")\nSourceAnchor({row_obj}, {col_obj}, \"{}\", \"{}\", \"{}\", \"{}\")",
                escape_abrial_str(&ctx),
                escape_abrial_str(version),
                escape_abrial_str(filename),
                escape_abrial_str(&row_anchor),
                escape_abrial_str(version),
                &row_hash[..16]
            );
            candidates.push(ExtractedCandidate {
                row_label: row_obj,
                col_label: col_obj,
                relation: "Mentions".to_string(),
                anchor: row_anchor,
                content_hash: row_hash[..16].to_string(),
                candidate_ddl: ddl,
                note: format!("Markdown table row under '{heading}' (status=mentioned)"),
            });
        }

        // Also emit inline mentions (strictly status="mentioned"!).
        for m in &mentions {
            if candidates.len() >= max_candidates {
                break;
            }
            let ent_ident = sanitize_abrial_ident(m, "Ent");
            let ddl = format!(
                "{sec_ident}:DocSection\n{ent_ident}:DocEntity\nMentions({sec_ident}, {ent_ident}, \"{}\", \"{}\", \"mentioned\")\nSourceAnchor({sec_ident}, {ent_ident}, \"{}\", \"{}\", \"{}\", \"{}\")",
                escape_abrial_str(heading),
                escape_abrial_str(version),
                escape_abrial_str(filename),
                escape_abrial_str(&anchor),
                escape_abrial_str(version),
                &content_hash[..16]
            );
            candidates.push(ExtractedCandidate {
                row_label: sec_ident.clone(),
                col_label: ent_ident,
                relation: "Mentions".to_string(),
                anchor: anchor.clone(),
                content_hash: content_hash[..16].to_string(),
                candidate_ddl: ddl,
                note: format!("Mention in '{heading}' (Mentioned != Applicable)"),
            });
        }

        sections.push(IngestedSection {
            anchor,
            heading: heading.to_string(),
            line_start: start,
            line_end: end,
            content_hash: content_hash[..16].to_string(),
            excerpt,
            mentions,
        });
    };

    for (idx, line) in lines.iter().enumerate() {
        let line_no = idx + 1;
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') {
            let hashes = trimmed.chars().take_while(|&c| c == '#').count();
            let title = trimmed[hashes..].trim();
            if hashes <= 6 && !title.is_empty() {
                if !cur_lines.is_empty() || cur_heading != filename {
                    flush_section(
                        &cur_heading,
                        cur_start,
                        line_no.saturating_sub(1).max(cur_start),
                        &cur_lines,
                        &mut sections,
                        &mut candidates,
                        &mut anchor_counts,
                    );
                }
                cur_heading = title.to_string();
                cur_start = line_no;
                cur_lines.clear();
                continue;
            }
        }
        cur_lines.push(line);
    }
    flush_section(
        &cur_heading,
        cur_start,
        lines.len().max(cur_start),
        &cur_lines,
        &mut sections,
        &mut candidates,
        &mut anchor_counts,
    );

    (sections, candidates, warnings)
}

fn ingest_csv(
    filename: &str,
    version: &str,
    content: &str,
    max_candidates: usize,
) -> (Vec<IngestedSection>, Vec<ExtractedCandidate>, Vec<String>) {
    let mut sections = Vec::new();
    let mut candidates = Vec::new();
    let mut warnings = Vec::new();
    let non_empty: Vec<(usize, &str)> = content
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .collect();
    if non_empty.len() < 2 {
        warnings.push("CSV input has fewer than 2 non-empty lines (header + rows).".to_string());
        return (sections, candidates, warnings);
    }
    let delim = detect_csv_delimiter(non_empty[0].1);
    let headers: Vec<String> = parse_csv_line(non_empty[0].1, delim)
        .into_iter()
        .map(|h| h.to_ascii_lowercase())
        .collect();

    let find_col = |names: &[&str], fallback: usize| -> usize {
        headers
            .iter()
            .position(|h| names.iter().any(|n| h == n))
            .unwrap_or(fallback)
    };
    let from_idx = find_col(&["from", "source", "row", "subject", "doc", "component"], 0);
    let to_idx = find_col(&["to", "target", "col", "object", "norm", "capability"], 1);
    let ctx_idx = headers.iter().position(|h| {
        matches!(
            h.as_str(),
            "note" | "context" | "action" | "evidence" | "description"
        )
    });

    for (row_num, (line_idx, raw_line)) in non_empty.iter().skip(1).enumerate() {
        let cols = parse_csv_line(raw_line, delim);
        if cols.len() <= from_idx.max(to_idx) {
            warnings.push(format!(
                "Skipped malformed CSV row at line {}",
                line_idx + 1
            ));
            continue;
        }
        let from_raw = &cols[from_idx];
        let to_raw = &cols[to_idx];
        if from_raw.is_empty() || to_raw.is_empty() {
            continue;
        }
        let row_obj = sanitize_abrial_ident(from_raw, "Row");
        let col_obj = sanitize_abrial_ident(to_raw, "Col");
        let ctx = ctx_idx
            .and_then(|i| cols.get(i))
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("CSV row {}", row_num + 1));
        let anchor = format!("row-{}", row_num + 1);
        let hash = sha256_hex(raw_line.as_bytes());
        let short_hash = hash[..16].to_string();

        sections.push(IngestedSection {
            anchor: anchor.clone(),
            heading: format!("{from_raw} -> {to_raw}"),
            line_start: line_idx + 1,
            line_end: line_idx + 1,
            content_hash: short_hash.clone(),
            excerpt: raw_line.chars().take(160).collect(),
            mentions: vec![row_obj.clone(), col_obj.clone()],
        });

        if candidates.len() < max_candidates {
            let ddl = format!(
                "{row_obj}:DocSection\n{col_obj}:DocEntity\nMentions({row_obj}, {col_obj}, \"{}\", \"{}\", \"mentioned\")\nSourceAnchor({row_obj}, {col_obj}, \"{}\", \"{}\", \"{}\", \"{short_hash}\")",
                escape_abrial_str(&ctx),
                escape_abrial_str(version),
                escape_abrial_str(filename),
                escape_abrial_str(&anchor),
                escape_abrial_str(version),
            );
            candidates.push(ExtractedCandidate {
                row_label: row_obj,
                col_label: col_obj,
                relation: "Mentions".to_string(),
                anchor,
                content_hash: short_hash,
                candidate_ddl: ddl,
                note: format!("CSV row {}: {ctx}", row_num + 1),
            });
        }
    }
    (sections, candidates, warnings)
}

fn ingest_json_doc(
    filename: &str,
    version: &str,
    content: &str,
    max_candidates: usize,
) -> (Vec<IngestedSection>, Vec<ExtractedCandidate>, Vec<String>) {
    let mut sections = Vec::new();
    let mut candidates = Vec::new();
    let mut warnings = Vec::new();
    let val = match parse_json(content) {
        Ok(v) => v,
        Err(e) => {
            warnings.push(format!("Invalid JSON document: {e}"));
            return (sections, candidates, warnings);
        }
    };
    let arr: &[JsonValue] = if let Some(a) = val.as_array() {
        a
    } else if let Some(a) = val
        .get("items")
        .or_else(|| val.get("rows"))
        .or_else(|| val.get("edges"))
        .and_then(JsonValue::as_array)
    {
        a
    } else {
        warnings.push(
            "JSON document must be an array or object with 'items'/'rows'/'edges' array."
                .to_string(),
        );
        return (sections, candidates, warnings);
    };

    for (idx, item) in arr.iter().enumerate() {
        let from_raw = item
            .get("from")
            .or_else(|| item.get("source"))
            .or_else(|| item.get("row"))
            .or_else(|| item.get("id"))
            .and_then(JsonValue::as_str)
            .unwrap_or("");
        let to_raw = item
            .get("to")
            .or_else(|| item.get("target"))
            .or_else(|| item.get("col"))
            .or_else(|| item.get("norm"))
            .and_then(JsonValue::as_str)
            .unwrap_or("");
        if from_raw.is_empty() || to_raw.is_empty() {
            warnings.push(format!("Skipped JSON item #{idx}: missing from/to fields"));
            continue;
        }
        let ctx = item
            .get("note")
            .or_else(|| item.get("context"))
            .or_else(|| item.get("action"))
            .or_else(|| item.get("description"))
            .and_then(JsonValue::as_str)
            .unwrap_or("JSON record");
        let anchor = item
            .get("anchor")
            .and_then(JsonValue::as_str)
            .map(String::from)
            .unwrap_or_else(|| format!("item-{}", idx + 1));
        let raw_sig = format!("{from_raw}|{to_raw}|{ctx}|{anchor}");
        let short_hash = sha256_hex(raw_sig.as_bytes())[..16].to_string();
        let row_obj = sanitize_abrial_ident(from_raw, "Row");
        let col_obj = sanitize_abrial_ident(to_raw, "Col");

        sections.push(IngestedSection {
            anchor: anchor.clone(),
            heading: format!("{from_raw} -> {to_raw}"),
            line_start: idx + 1,
            line_end: idx + 1,
            content_hash: short_hash.clone(),
            excerpt: ctx.chars().take(160).collect(),
            mentions: vec![row_obj.clone(), col_obj.clone()],
        });

        if candidates.len() < max_candidates {
            let ddl = format!(
                "{row_obj}:DocSection\n{col_obj}:DocEntity\nMentions({row_obj}, {col_obj}, \"{}\", \"{}\", \"mentioned\")\nSourceAnchor({row_obj}, {col_obj}, \"{}\", \"{}\", \"{}\", \"{short_hash}\")",
                escape_abrial_str(ctx),
                escape_abrial_str(version),
                escape_abrial_str(filename),
                escape_abrial_str(&anchor),
                escape_abrial_str(version),
            );
            candidates.push(ExtractedCandidate {
                row_label: row_obj,
                col_label: col_obj,
                relation: "Mentions".to_string(),
                anchor,
                content_hash: short_hash,
                candidate_ddl: ddl,
                note: format!("JSON item #{}: {ctx}", idx + 1),
            });
        }
    }
    (sections, candidates, warnings)
}

fn ingest_plain_text(
    filename: &str,
    version: &str,
    content: &str,
    max_candidates: usize,
) -> (Vec<IngestedSection>, Vec<ExtractedCandidate>, Vec<String>) {
    let mut sections = Vec::new();
    let mut candidates = Vec::new();
    let warnings = Vec::new();

    let mut para_idx = 0usize;
    let mut cur = Vec::new();
    let mut start_line = 1usize;
    let lines: Vec<&str> = content.lines().collect();

    let mut flush = |buf: &mut Vec<&str>, start: usize, end: usize| {
        if buf.is_empty() {
            return;
        }
        para_idx += 1;
        let text = buf.join("\n").trim().to_string();
        buf.clear();
        if text.is_empty() {
            return;
        }
        let anchor = format!("para-{para_idx}");
        let short_hash = sha256_hex(text.as_bytes())[..16].to_string();
        let mentions = extract_inline_mentions(&text);
        let heading = format!("Paragraph {para_idx}");
        let sec_ident = sanitize_abrial_ident(&format!("Para_{para_idx}"), "Para");

        for m in &mentions {
            if candidates.len() >= max_candidates {
                break;
            }
            let ent = sanitize_abrial_ident(m, "Ent");
            let ddl = format!(
                "{sec_ident}:DocSection\n{ent}:DocEntity\nMentions({sec_ident}, {ent}, \"{}\", \"{}\", \"mentioned\")\nSourceAnchor({sec_ident}, {ent}, \"{}\", \"{}\", \"{}\", \"{short_hash}\")",
                escape_abrial_str(&heading),
                escape_abrial_str(version),
                escape_abrial_str(filename),
                escape_abrial_str(&anchor),
                escape_abrial_str(version),
            );
            candidates.push(ExtractedCandidate {
                row_label: sec_ident.clone(),
                col_label: ent,
                relation: "Mentions".to_string(),
                anchor: anchor.clone(),
                content_hash: short_hash.clone(),
                candidate_ddl: ddl,
                note: format!("Mention in {heading} (status=mentioned)"),
            });
        }
        sections.push(IngestedSection {
            anchor,
            heading,
            line_start: start,
            line_end: end,
            content_hash: short_hash,
            excerpt: text.chars().take(160).collect(),
            mentions,
        });
    };

    for (i, line) in lines.iter().enumerate() {
        if line.trim().is_empty() {
            flush(&mut cur, start_line, i);
            start_line = i + 2;
        } else {
            if cur.is_empty() {
                start_line = i + 1;
            }
            cur.push(line);
        }
    }
    flush(&mut cur, start_line, lines.len().max(start_line));
    (sections, candidates, warnings)
}

const DOC_INGEST_SCHEMA_DDL: &str = r#"
DocSection:CLASS()
DocEntity:CLASS()
Mentions:LINK(From:{&DocSection}, To:{&DocEntity}, Context:[STR], Version:[STR], Status:[STR])
SourceAnchor:LINK(From:{&DocSection}, To:{&DocEntity}, File:[STR], Anchor:[STR], Version:[STR], Hash:[STR])
"#;

impl Network {
    /// Ensures base document-anchor classes and links exist before ingesting arbitrary documents.
    fn ensure_doc_ingest_schema(&mut self) -> AbrialResult<()> {
        if self.class_id("DocSection").is_none() {
            load_ddl(self, "DocSection:CLASS()\n", false)?;
        }
        if self.class_id("DocEntity").is_none() {
            load_ddl(self, "DocEntity:CLASS()\n", false)?;
        }
        if self.link_id("Mentions").is_none() {
            load_ddl(
                self,
                "Mentions:LINK(From:{&DocSection}, To:{&DocEntity}, Context:[STR], Version:[STR], Status:[STR])\n",
                false,
            )?;
        }
        if self.link_id("SourceAnchor").is_none() {
            load_ddl(
                self,
                "SourceAnchor:LINK(From:{&DocSection}, To:{&DocEntity}, File:[STR], Anchor:[STR], Version:[STR], Hash:[STR])\n",
                false,
            )?;
        }
        Ok(())
    }

    /// Collects existing `(file, anchor) -> hash` pairs from `SourceAnchor` facts for drift detection.
    fn collect_existing_anchor_hashes(&self, filename: &str) -> BTreeMap<String, String> {
        let mut map = BTreeMap::new();
        let Some(lid) = self.link_id("SourceAnchor") else {
            return map;
        };
        for f in self.facts() {
            if f.link_id != lid || f.args.len() < 6 {
                continue;
            }
            let file_s = self.display_object(f.args[2]);
            let file_clean = file_s.trim_matches('"');
            if file_clean != filename {
                continue;
            }
            let anc_s = self.display_object(f.args[3]);
            let anc_clean = anc_s.trim_matches('"').to_string();
            let hash_s = self.display_object(f.args[5]);
            let hash_clean = hash_s.trim_matches('"').to_string();
            map.insert(anc_clean, hash_clean);
        }
        map
    }

    /// Deterministically ingests a Markdown, CSV, JSON, or plain text document with per-section
    /// `SourceAnchor` hashes, automated `Anchor Impact` drift detection, and strict epistemic separation
    /// (`DraftL2` Machine cells OR `mentioned` direct anchors — never auto-promoting to `applicable` / `Canon`).
    pub fn ingest_document(
        &mut self,
        req: &DocumentIngestRequest,
    ) -> AbrialResult<DocumentIngestReport> {
        if req.content.trim().is_empty() {
            return Err(AbrialError::Schema(
                "Document content cannot be empty".to_string(),
            ));
        }
        let filename = if req.filename.trim().is_empty() {
            "document.md".to_string()
        } else {
            req.filename.trim().to_string()
        };
        let version = if req.version.trim().is_empty() {
            "v1".to_string()
        } else {
            req.version.trim().to_string()
        };
        let detected_format = req.format.resolve(&filename, &req.content);
        let document_sha256 = sha256_hex(req.content.as_bytes());
        let max_cands = req.max_candidates.clamp(1, 200);

        let (sections, candidates, mut warnings) = match detected_format {
            DocumentFormat::Markdown => {
                ingest_markdown(&filename, &version, &req.content, max_cands)
            }
            DocumentFormat::Csv => ingest_csv(&filename, &version, &req.content, max_cands),
            DocumentFormat::Json => ingest_json_doc(&filename, &version, &req.content, max_cands),
            DocumentFormat::Text | DocumentFormat::Auto => {
                ingest_plain_text(&filename, &version, &req.content, max_cands)
            }
        };

        // 1. Check Anchor Impact drift against any previously anchored hashes for `filename`.
        let mut changed_anchors = Vec::new();
        let mut total_marked_stale = 0usize;
        if req.check_anchor_impact {
            let existing = self.collect_existing_anchor_hashes(&filename);
            let mut checked_anchor_keys: BTreeMap<String, String> = BTreeMap::new();
            for s in &sections {
                checked_anchor_keys.insert(s.anchor.clone(), s.content_hash.clone());
            }
            for c in &candidates {
                checked_anchor_keys.insert(c.anchor.clone(), c.content_hash.clone());
            }
            for (anc, new_h) in checked_anchor_keys {
                if let Some(old_h) = existing.get(&anc) {
                    if old_h != &new_h {
                        let filter = MatrixGraphFilter {
                            row_class: "DocSection".to_string(),
                            col_class: "DocEntity".to_string(),
                            include_derived: true,
                            ..MatrixGraphFilter::default()
                        };
                        let impact = self
                            .analyze_anchor_impact(
                                &filter,
                                &filename,
                                Some(&anc),
                                Some(&new_h),
                                true,
                            )
                            .ok();
                        let (dir_cnt, der_cnt, stale_cnt) = match impact {
                            Some(imp) => (
                                imp.affected_direct_ids.len(),
                                imp.affected_derived_ids.len(),
                                imp.marked_stale_count,
                            ),
                            None => (0, 0, 0),
                        };
                        total_marked_stale += stale_cnt;
                        changed_anchors.push(ChangedAnchorInfo {
                            file: filename.clone(),
                            anchor: anc,
                            old_hash: old_h.clone(),
                            new_hash: new_h,
                            affected_direct_count: dir_cnt,
                            affected_derived_count: der_cnt,
                            marked_stale_count: stale_cnt,
                        });
                    }
                }
            }
        }

        // 2. Ensure base DocSection/DocEntity/Mentions/SourceAnchor schema exists so Dry-Run / Direct work seamlessly.
        let mut can_use_default_schema = true;
        if let Some(sa_id) = self.link_id("SourceAnchor") {
            if let Some(ldef) = self.link_def(sa_id) {
                if ldef.arity() != 6 || ldef.aspects[0].form.domain_name != "DocSection" {
                    // Existing domain cartridge already defines SourceAnchor over its own classes; keep it intact!
                    can_use_default_schema = false;
                }
            }
        }
        if can_use_default_schema {
            self.ensure_doc_ingest_schema()?;
        } else if self.class_id("DocSection").is_none() || self.class_id("DocEntity").is_none() {
            let _ = load_ddl(
                self,
                "DocSection:CLASS()\nDocEntity:CLASS()\nMentions:LINK(From:{&DocSection}, To:{&DocEntity}, Context:[STR], Version:[STR], Status:[STR])\n",
                false,
            );
        }

        // 3. Apply according to mode (`DraftL2` = safe Machine L2 cells; `AssertDirect` = mentioned anchors).
        let mut planted_l2_cell_ids = Vec::new();
        let mut asserted_facts_count = 0usize;
        let actor_id = if req.actor_id.trim().is_empty() {
            "doc_ingestor"
        } else {
            req.actor_id.trim()
        };

        // Append brief L1 trace message noting the ingested document & SHA-256 digest.
        let _ = self.dialog4_say(
            ActorKind::Machine,
            actor_id,
            &format!(
                "Ingested {} ({}, {}, sha256={}…): {} section(s), {} candidate(s), {} drifted anchor(s).",
                filename,
                detected_format.as_str(),
                version,
                &document_sha256[..12],
                sections.len(),
                candidates.len(),
                changed_anchors.len()
            ),
            req.timestamp,
            None,
            vec!["doc_ingest".to_string(), detected_format.as_str().to_string()],
        );

        match req.mode {
            IngestMode::DraftL2 => {
                for cand in &candidates {
                    let ddl_to_plant = if can_use_default_schema {
                        cand.candidate_ddl.clone()
                    } else {
                        // Omit conflicting SourceAnchor line if KB already binds SourceAnchor to different domain classes.
                        cand.candidate_ddl
                            .lines()
                            .filter(|l| !l.starts_with("SourceAnchor("))
                            .collect::<Vec<_>>()
                            .join("\n")
                    };
                    match self.dialog4_plant_cell(
                        &cand.row_label,
                        &cand.col_label,
                        &format!("{}: {} → {}", filename, cand.row_label, cand.col_label),
                        &ddl_to_plant,
                        &cand.note,
                        Vec::new(),
                        actor_id,
                        ActorKind::Machine,
                        req.timestamp,
                    ) {
                        Ok(cell) => planted_l2_cell_ids.push(cell.cell_id),
                        Err(e) => warnings.push(format!("Skipped L2 cell '{}': {e}", cand.anchor)),
                    }
                }
            }
            IngestMode::AssertDirect => {
                for cand in &candidates {
                    let ddl_to_load = if can_use_default_schema {
                        cand.candidate_ddl.clone()
                    } else {
                        cand.candidate_ddl
                            .lines()
                            .filter(|l| !l.starts_with("SourceAnchor("))
                            .collect::<Vec<_>>()
                            .join("\n")
                    };
                    match load_ddl(self, &ddl_to_load, false) {
                        Ok(rep) => asserted_facts_count += rep.facts_loaded,
                        Err(e) => {
                            warnings
                                .push(format!("Skipped direct candidate '{}': {e}", cand.anchor));
                        }
                    }
                }
            }
        }

        Ok(DocumentIngestReport {
            filename,
            detected_format,
            version,
            mode: req.mode,
            document_sha256,
            sections,
            candidates,
            planted_l2_cell_ids,
            asserted_facts_count,
            changed_anchors,
            total_marked_stale,
            warnings,
        })
    }
}

pub fn document_ingest_report_to_json(r: &DocumentIngestReport) -> String {
    let secs: Vec<String> = r
        .sections
        .iter()
        .map(|s| {
            let ms: Vec<String> = s.mentions.iter().map(|m| json_str(m)).collect();
            format!(
                "{{\"anchor\":{},\"heading\":{},\"line_start\":{},\"line_end\":{},\"content_hash\":{},\"excerpt\":{},\"mentions\":[{}]}}",
                json_str(&s.anchor),
                json_str(&s.heading),
                s.line_start,
                s.line_end,
                json_str(&s.content_hash),
                json_str(&s.excerpt),
                ms.join(",")
            )
        })
        .collect();
    let cands: Vec<String> = r
        .candidates
        .iter()
        .map(|c| {
            format!(
                "{{\"row_label\":{},\"col_label\":{},\"relation\":{},\"anchor\":{},\"content_hash\":{},\"candidate_ddl\":{},\"note\":{}}}",
                json_str(&c.row_label),
                json_str(&c.col_label),
                json_str(&c.relation),
                json_str(&c.anchor),
                json_str(&c.content_hash),
                json_str(&c.candidate_ddl),
                json_str(&c.note)
            )
        })
        .collect();
    let l2_ids: Vec<String> = r
        .planted_l2_cell_ids
        .iter()
        .map(|id| json_str(id))
        .collect();
    let changed: Vec<String> = r
        .changed_anchors
        .iter()
        .map(|ca| {
            format!(
                "{{\"file\":{},\"anchor\":{},\"old_hash\":{},\"new_hash\":{},\"affected_direct_count\":{},\"affected_derived_count\":{},\"marked_stale_count\":{}}}",
                json_str(&ca.file),
                json_str(&ca.anchor),
                json_str(&ca.old_hash),
                json_str(&ca.new_hash),
                ca.affected_direct_count,
                ca.affected_derived_count,
                ca.marked_stale_count
            )
        })
        .collect();
    let warns: Vec<String> = r.warnings.iter().map(|w| json_str(w)).collect();
    format!(
        "{{\"filename\":{},\"detected_format\":{},\"version\":{},\"mode\":{},\"document_sha256\":{},\"sections_count\":{},\"candidates_count\":{},\"planted_l2_count\":{},\"asserted_facts_count\":{},\"changed_anchors_count\":{},\"total_marked_stale\":{},\"sections\":[{}],\"candidates\":[{}],\"planted_l2_cell_ids\":[{}],\"changed_anchors\":[{}],\"warnings\":[{}]}}",
        json_str(&r.filename),
        json_str(r.detected_format.as_str()),
        json_str(&r.version),
        json_str(r.mode.as_str()),
        json_str(&r.document_sha256),
        r.sections.len(),
        r.candidates.len(),
        r.planted_l2_cell_ids.len(),
        r.asserted_facts_count,
        r.changed_anchors.len(),
        r.total_marked_stale,
        secs.join(","),
        cands.join(","),
        l2_ids.join(","),
        changed.join(","),
        warns.join(",")
    )
}

// =============================================================================
// Portable Cryptographically Signed Domain Cartridge Packs (`abrial-cartridge-v1`)
// =============================================================================

/// Self-contained portable domain cartridge (`*.cartridge.json`) with SHA-256 & optional Ed25519 signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DomainCartridgePack {
    pub cartridge_id: String,
    pub name: String,
    pub version: String,
    pub domain: String,
    pub description: String,
    pub author: String,
    pub tags: Vec<String>,
    pub default_matrix_row_class: Option<String>,
    pub default_matrix_col_class: Option<String>,
    pub schema_and_rules_ddl: String,
    pub sample_queries: Vec<String>,
    pub sample_dialog4_prompts: Vec<String>,
    pub created_at: u64,
    pub pack_sha256: String,
    pub signer_id: Option<String>,
    pub signer_pubkey_hex: Option<String>,
    pub signature_hex: Option<String>,
}

/// Result of installing a verified `DomainCartridgePack` into a `Network`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CartridgeInstallReport {
    pub cartridge_id: String,
    pub name: String,
    pub version: String,
    pub pack_sha256: String,
    pub ed25519_verified: bool,
    pub classes_loaded: usize,
    pub links_loaded: usize,
    pub rules_loaded: usize,
    pub facts_loaded: usize,
    pub tests: TestSuiteReport,
}

fn compute_cartridge_sha256(
    cartridge_id: &str,
    name: &str,
    version: &str,
    domain: &str,
    schema_and_rules_ddl: &str,
    sample_queries: &[String],
) -> String {
    let payload = format!(
        "abrial-cartridge-v1|{}|{}|{}|{}|{}|{}",
        cartridge_id,
        name,
        version,
        domain,
        sha256_hex(schema_and_rules_ddl.as_bytes()),
        sha256_hex(sample_queries.join("\n").as_bytes())
    );
    sha256_hex(payload.as_bytes())
}

impl DomainCartridgePack {
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        cartridge_id: impl Into<String>,
        name: impl Into<String>,
        version: impl Into<String>,
        domain: impl Into<String>,
        description: impl Into<String>,
        author: impl Into<String>,
        tags: Vec<String>,
        default_matrix_row_class: Option<String>,
        default_matrix_col_class: Option<String>,
        schema_and_rules_ddl: impl Into<String>,
        sample_queries: Vec<String>,
        sample_dialog4_prompts: Vec<String>,
        created_at: u64,
        signer_id: Option<String>,
        signing_seed_hex: Option<&str>,
    ) -> AbrialResult<Self> {
        let cartridge_id = cartridge_id.into();
        let name = name.into();
        let version = version.into();
        let domain = domain.into();
        let schema_and_rules_ddl = schema_and_rules_ddl.into();
        let pack_sha256 = compute_cartridge_sha256(
            &cartridge_id,
            &name,
            &version,
            &domain,
            &schema_and_rules_ddl,
            &sample_queries,
        );
        let (sid, pk, sig) = if let Some(seed_hex) = signing_seed_hex {
            let kp = Ed25519Keypair::from_seed_hex(seed_hex).map_err(|e| {
                AbrialError::TrustViolation {
                    code: "INVALID_SIGNING_SEED".to_string(),
                    message: format!("Invalid Ed25519 seed for cartridge pack: {e}"),
                }
            })?;
            let sig_hex = kp.sign_hex(pack_sha256.as_bytes());
            (
                Some(signer_id.unwrap_or_else(|| "cartridge_author".to_string())),
                Some(kp.public_key_hex()),
                Some(sig_hex),
            )
        } else {
            (None, None, None)
        };
        Ok(Self {
            cartridge_id,
            name,
            version,
            domain,
            description: description.into(),
            author: author.into(),
            tags,
            default_matrix_row_class,
            default_matrix_col_class,
            schema_and_rules_ddl,
            sample_queries,
            sample_dialog4_prompts,
            created_at,
            pack_sha256,
            signer_id: sid,
            signer_pubkey_hex: pk,
            signature_hex: sig,
        })
    }

    /// Exports a live `Network` as a portable (optionally Ed25519-signed) `DomainCartridgePack`.
    #[allow(clippy::too_many_arguments)]
    pub fn export_from_network(
        net: &Network,
        cartridge_id: &str,
        name: &str,
        version: &str,
        domain: &str,
        description: &str,
        author: &str,
        created_at: u64,
        signer_id: Option<String>,
        signing_seed_hex: Option<&str>,
    ) -> AbrialResult<Self> {
        let mut user_classes: Vec<String> = net
            .classes()
            .filter(|c| !c.is_nucleo)
            .map(|c| c.name.clone())
            .collect();
        user_classes.sort();
        let row_cls = user_classes.first().cloned();
        let col_cls = user_classes.get(1).cloned().or_else(|| row_cls.clone());
        let sample_queries: Vec<String> = net
            .links()
            .filter(|l| !l.is_nucleo)
            .take(4)
            .map(|l| {
                let vars: Vec<String> = (0..l.arity()).map(|i| format!("V{}", i + 1)).collect();
                format!("{}({})", l.name, vars.join(", "))
            })
            .collect();
        Self::build(
            cartridge_id,
            name,
            version,
            domain,
            description,
            author,
            vec!["abrial".to_string(), domain.to_string()],
            row_cls,
            col_cls,
            export_ddl(net),
            sample_queries,
            vec!["PLANT Row | Col | DDL | Evidence".to_string()],
            created_at,
            signer_id,
            signing_seed_hex,
        )
    }

    pub fn to_json(&self) -> String {
        let tags: Vec<String> = self.tags.iter().map(|t| json_str(t)).collect();
        let queries: Vec<String> = self.sample_queries.iter().map(|q| json_str(q)).collect();
        let prompts: Vec<String> = self
            .sample_dialog4_prompts
            .iter()
            .map(|p| json_str(p))
            .collect();
        format!(
            "{{\"format\":\"abrial-cartridge-v1\",\"cartridge_id\":{},\"name\":{},\"version\":{},\"domain\":{},\"description\":{},\"author\":{},\"tags\":[{}],\"default_matrix_row_class\":{},\"default_matrix_col_class\":{},\"schema_and_rules_ddl\":{},\"sample_queries\":[{}],\"sample_dialog4_prompts\":[{}],\"created_at\":{},\"pack_sha256\":{},\"signer_id\":{},\"signer_pubkey_hex\":{},\"signature_hex\":{}}}",
            json_str(&self.cartridge_id),
            json_str(&self.name),
            json_str(&self.version),
            json_str(&self.domain),
            json_str(&self.description),
            json_str(&self.author),
            tags.join(","),
            json_opt_str(self.default_matrix_row_class.as_deref()),
            json_opt_str(self.default_matrix_col_class.as_deref()),
            json_str(&self.schema_and_rules_ddl),
            queries.join(","),
            prompts.join(","),
            self.created_at,
            json_str(&self.pack_sha256),
            json_opt_str(self.signer_id.as_deref()),
            json_opt_str(self.signer_pubkey_hex.as_deref()),
            json_opt_str(self.signature_hex.as_deref())
        )
    }

    /// Parses and cryptographically verifies SHA-256 integrity and optional Ed25519 signature.
    pub fn parse_and_verify(v: &JsonValue) -> Result<Self, String> {
        let fmt = v
            .get("format")
            .and_then(JsonValue::as_str)
            .ok_or("Cartridge missing 'format'")?;
        if fmt != "abrial-cartridge-v1" {
            return Err(format!(
                "Unsupported cartridge format '{fmt}' (expected 'abrial-cartridge-v1')"
            ));
        }
        let cartridge_id = v
            .get("cartridge_id")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("Cartridge missing 'cartridge_id'")?
            .to_string();
        let name = v
            .get("name")
            .and_then(JsonValue::as_str)
            .unwrap_or(&cartridge_id)
            .to_string();
        let version = v
            .get("version")
            .and_then(JsonValue::as_str)
            .unwrap_or("1.0.0")
            .to_string();
        let domain = v
            .get("domain")
            .and_then(JsonValue::as_str)
            .unwrap_or("general")
            .to_string();
        let description = v
            .get("description")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string();
        let author = v
            .get("author")
            .and_then(JsonValue::as_str)
            .unwrap_or("unknown")
            .to_string();
        let tags: Vec<String> = v
            .get("tags")
            .and_then(JsonValue::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(JsonValue::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();
        let default_matrix_row_class = v
            .get("default_matrix_row_class")
            .and_then(JsonValue::as_str)
            .map(String::from);
        let default_matrix_col_class = v
            .get("default_matrix_col_class")
            .and_then(JsonValue::as_str)
            .map(String::from);
        let schema_and_rules_ddl = v
            .get("schema_and_rules_ddl")
            .and_then(JsonValue::as_str)
            .ok_or("Cartridge missing 'schema_and_rules_ddl'")?
            .to_string();
        let sample_queries: Vec<String> = v
            .get("sample_queries")
            .and_then(JsonValue::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(JsonValue::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();
        let sample_dialog4_prompts: Vec<String> = v
            .get("sample_dialog4_prompts")
            .and_then(JsonValue::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(JsonValue::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();
        let created_at = v.get("created_at").and_then(JsonValue::as_u64).unwrap_or(0);

        let claimed_sha = v
            .get("pack_sha256")
            .and_then(JsonValue::as_str)
            .ok_or("Cartridge missing 'pack_sha256'")?;
        let computed_sha = compute_cartridge_sha256(
            &cartridge_id,
            &name,
            &version,
            &domain,
            &schema_and_rules_ddl,
            &sample_queries,
        );
        if claimed_sha != computed_sha {
            return Err(format!(
                "Cartridge SHA-256 mismatch (tampered pack): expected {computed_sha}, got {claimed_sha}"
            ));
        }

        let signer_id = v
            .get("signer_id")
            .and_then(JsonValue::as_str)
            .map(String::from);
        let signer_pubkey_hex = v
            .get("signer_pubkey_hex")
            .and_then(JsonValue::as_str)
            .map(String::from);
        let signature_hex = v
            .get("signature_hex")
            .and_then(JsonValue::as_str)
            .map(String::from);
        if let Some(ref sig) = signature_hex {
            let pk = signer_pubkey_hex
                .as_deref()
                .ok_or("Cartridge has signature_hex but missing signer_pubkey_hex")?;
            crate::ed25519::verify_signature_hex(pk, computed_sha.as_bytes(), sig)
                .map_err(|e| format!("Cartridge Ed25519 signature invalid: {e}"))?;
        }

        Ok(Self {
            cartridge_id,
            name,
            version,
            domain,
            description,
            author,
            tags,
            default_matrix_row_class,
            default_matrix_col_class,
            schema_and_rules_ddl,
            sample_queries,
            sample_dialog4_prompts,
            created_at,
            pack_sha256: computed_sha,
            signer_id,
            signer_pubkey_hex,
            signature_hex,
        })
    }
}

impl Network {
    /// Installs a verified `DomainCartridgePack` into `self` and runs its embedded `:TEST(...)` suite.
    pub fn install_cartridge_pack(
        &mut self,
        pack: &DomainCartridgePack,
        run_rules: bool,
    ) -> AbrialResult<CartridgeInstallReport> {
        let rep = load_ddl(self, &pack.schema_and_rules_ddl, run_rules)?;
        let tests = self.run_tests();
        Ok(CartridgeInstallReport {
            cartridge_id: pack.cartridge_id.clone(),
            name: pack.name.clone(),
            version: pack.version.clone(),
            pack_sha256: pack.pack_sha256.clone(),
            ed25519_verified: pack.signature_hex.is_some(),
            classes_loaded: rep.classes_loaded,
            links_loaded: rep.links_loaded,
            rules_loaded: rep.rules_loaded,
            facts_loaded: rep.facts_loaded,
            tests,
        })
    }
}

pub fn cartridge_install_report_to_json(r: &CartridgeInstallReport) -> String {
    format!(
        "{{\"cartridge_id\":{},\"name\":{},\"version\":{},\"pack_sha256\":{},\"ed25519_verified\":{},\"classes_loaded\":{},\"links_loaded\":{},\"rules_loaded\":{},\"facts_loaded\":{},\"tests\":{}}}",
        json_str(&r.cartridge_id),
        json_str(&r.name),
        json_str(&r.version),
        json_str(&r.pack_sha256),
        r.ed25519_verified,
        r.classes_loaded,
        r.links_loaded,
        r.rules_loaded,
        r.facts_loaded,
        crate::json::test_suite_report_to_json(&r.tests)
    )
}

/// Built-in cryptographically signed reference Domain Cartridge catalog ready for 1-click install.
pub fn builtin_cartridge_catalog() -> Vec<DomainCartridgePack> {
    let kp = Ed25519Keypair::from_passphrase("abrial_official", "abrial-builtin-cartridge-v1");
    let seed = kp.seed_hex();

    let tech_spec = DomainCartridgePack::build(
        "tech-spec-audit",
        "Technical Architecture & Spec-Matrix Audit",
        "1.0.0",
        "software_architecture",
        "End-to-end component dataflow, test edges, recursive reachability VR, SourceAnchors, and embedded :TEST.",
        "Abrial Core Team",
        vec!["spec-matrix".into(), "architecture".into(), "audit".into()],
        Some("SpecComponent".into()),
        Some("SpecComponent".into()),
        r#"
SpecComponent:CLASS()
ApiGateway:SpecComponent
AuthService:SpecComponent
PolicyEngine:SpecComponent
AuditStore:SpecComponent
FlowEdge:LINK(From:{&SpecComponent}, To:{&SpecComponent}, Action:[STR], Role:[STR], Version:[STR], Status:[STR])
SpecAnchor:LINK(From:{&SpecComponent}, To:{&SpecComponent}, File:[STR], Anchor:[STR], Version:[STR], Hash:[STR])
FlowReaches:LINK(From(X):{&SpecComponent}, To(Y):{&SpecComponent})
FlowReaches(X, Y) :- FlowEdge(X, Y, A, R, V, S).
FlowReaches(X, Z) :- FlowEdge(X, Y, A, R, V, S), FlowReaches(Y, Z).
FlowEdge(ApiGateway, AuthService, "verify_jwt", "R_API", "v1", "measured_pass")
FlowEdge(AuthService, PolicyEngine, "check_rbac", "R_API", "v1", "measured_pass")
FlowEdge(PolicyEngine, AuditStore, "append_log", "R_API", "v1", "human_verified")
SpecAnchor(ApiGateway, AuthService, "gateway.rs", "verify_jwt()", "v1", "a1b2c3d4")
SpecAnchor(PolicyEngine, AuditStore, "audit.rs", "append_log()", "v1", "e5f6a7b8")
TestSpecReachable:TEST(
  EXPECT(FlowReaches(ApiGateway, AuditStore))
)
"#,
        vec![
            "FlowReaches(ApiGateway, X)".into(),
            "FlowEdge(X, Y, A, R, V, S)".into(),
        ],
        vec!["PLANT ApiGateway | AuditStore | FlowEdge(ApiGateway, AuditStore, \"direct_health\", \"R_API\", \"v1\", \"planned\") | Candidate edge".into()],
        1_770_000_000,
        Some("abrial_official".into()),
        Some(&seed),
    )
    .expect("builtin tech-spec-audit");

    let reg_comp = DomainCartridgePack::build(
        "regulatory-compliance",
        "Regulatory & Legal Document Applicability Audit",
        "1.0.0",
        "legal_compliance",
        "Enforces Mentioned != Applicable epistemic separation between raw citations and independent Human Guardian applicability rulings.",
        "Abrial Core Team",
        vec!["compliance".into(), "mentioned-ne-applicable".into(), "documents".into()],
        Some("RegDocument".into()),
        Some("RegClause".into()),
        r#"
RegDocument:CLASS()
RegClause:CLASS()
Doc_PolicyA:RegDocument
Doc_AuditB:RegDocument
Clause_Art9:RegClause
Clause_Sec29:RegClause
RegMention:LINK(Doc:{&RegDocument}, Clause:{&RegClause}, Excerpt:[STR], Version:[STR], Status:[STR])
RegApplicable:LINK(Doc:{&RegDocument}, Clause:{&RegClause}, Rationale:[STR], Author:[STR], Reviewer:[STR], Status:[STR])
RuleRegIndepReview:RULE(RegApplicable(D, C, Rat, Auth, Rev, St) => NE(Auth, Rev))
RegMention(Doc_PolicyA, Clause_Art9, "Mentions Art. 9 sensitive data handling", "v1", "mentioned")
RegApplicable(Doc_PolicyA, Clause_Art9, "Verified strict isolation rule applies", "analyst_alice", "guardian_bob", "human_verified")
RegMention(Doc_AuditB, Clause_Sec29, "Footnote reference only", "v1", "mentioned")
TestIndepGuardian:TEST(
  ASSERT(RegApplicable(Doc_AuditB, Clause_Sec29, "Self-approved invalid", "alice", "alice", "human_verified")),
  EXPECT_ROLLBACK
)
"#,
        vec![
            "RegMention(D, C, E, V, S)".into(),
            "RegApplicable(D, C, R, A, Rev, S)".into(),
        ],
        vec!["SAY Verify whether Clause_Sec29 applies to Doc_AuditB with independent reviewer.".into()],
        1_770_000_000,
        Some("abrial_official".into()),
        Some(&seed),
    )
    .expect("builtin regulatory-compliance");

    let proj_cmp = DomainCartridgePack::build(
        "project-comparison-matrix",
        "Multi-Project Architectural Comparison Matrix",
        "1.0.0",
        "architecture_comparison",
        "Structured 2D comparison of competing architectures/projects across capabilities with evidence anchors and gap detection.",
        "Abrial Core Team",
        vec!["comparison".into(), "matrix-graph".into(), "roadmap".into()],
        Some("EvalProject".into()),
        Some("EvalCapability".into()),
        r#"
EvalProject:CLASS()
EvalCapability:CLASS()
AbrialEngine:EvalProject
AI2DTab:EvalProject
GraphMatrixMethod:EvalProject
Cap_ActiveRules:EvalCapability
Cap_2D_DraftGrid:EvalCapability
Cap_CryptoTrust:EvalCapability
Cap_SourceAnchors:EvalCapability
CapSupport:LINK(Proj:{&EvalProject}, Cap:{&EvalCapability}, Evidence:[STR], Version:[STR], Status:[STR])
CapSupport(AbrialEngine, Cap_ActiveRules, "Backtracking RULE + VR engine", "v3.5", "measured_pass")
CapSupport(AbrialEngine, Cap_CryptoTrust, "RFC 8032 Ed25519 + SHA-256 WAL", "v3.5", "measured_pass")
CapSupport(AI2DTab, Cap_2D_DraftGrid, "L1->L2->L3->L4 2D dialog workbench", "v1", "human_verified")
CapSupport(GraphMatrixMethod, Cap_SourceAnchors, "Reversible Matrix<->Graph with honest denominators", "v1", "human_verified")
TestComparisonLoaded:TEST(
  EXPECT(CapSupport(AbrialEngine, Cap_CryptoTrust, E, V, S))
)
"#,
        vec!["CapSupport(P, C, E, V, S)".into()],
        vec!["PLANT AbrialEngine | Cap_2D_DraftGrid | CapSupport(AbrialEngine, Cap_2D_DraftGrid, \"Stage 12 integrated\", \"v3.5\", \"measured_pass\") | Integrated in Stage 12".into()],
        1_770_000_000,
        Some("abrial_official".into()),
        Some(&seed),
    )
    .expect("builtin project-comparison-matrix");

    let ms_api_kafka = DomainCartridgePack::build(
        "microservice-api-kafka-audit",
        "Microservice REST & Kafka Reverse-Engineering Audit",
        "1.0.0",
        "code_reverse_engineering",
        "Models polyglot microservices (Go/Kotlin/PHP/Ruby/Elixir/Rust/TS) with REST APIs, Kafka producers/consumers, code SourceAnchors, transitive VIRT EventFlow & ApiToConsumer tracing, and embedded :TEST.",
        "Abrial Core Team",
        vec![
            "code-scan".into(),
            "rest-api".into(),
            "kafka".into(),
            "microservices".into(),
        ],
        Some("MsService".into()),
        Some("MsKafkaTopic".into()),
        r#"
MsService:CLASS()
MsEndpoint:CLASS()
MsKafkaTopic:CLASS()
OrdersService:MsService
BillingService:MsService
NotificationService:MsService
EP_POST_Orders:MsEndpoint
EP_GET_Invoice:MsEndpoint
Topic_OrdersCreated:MsKafkaTopic
Topic_PaymentSettled:MsKafkaTopic
MsExposesApi:LINK(Svc:{&MsService}, Ep:{&MsEndpoint}, Method:[STR], Path:[STR], Handler:[STR], Version:[STR], Status:[STR])
MsProducesTopic:LINK(Svc:{&MsService}, Topic:{&MsKafkaTopic}, Handler:[STR], Version:[STR], Status:[STR])
MsConsumesTopic:LINK(Svc:{&MsService}, Topic:{&MsKafkaTopic}, Handler:[STR], Version:[STR], Status:[STR])
MsCodeAnchor:LINK(Svc:{&MsService}, Target:[STR], File:[STR], Anchor:[STR], Version:[STR], Hash:[STR])
MsServiceFlow:LINK(Producer(P):{&MsService}, Topic(T):{&MsKafkaTopic}, Consumer(C):{&MsService})
MsApiToConsumer:LINK(Endpoint(E):{&MsEndpoint}, Consumer(C):{&MsService})
MsServiceFlow(P, T, C) :- MsProducesTopic(P, T, H1, V1, S1), MsConsumesTopic(C, T, H2, V2, S2).
MsApiToConsumer(E, C) :- MsExposesApi(P, E, M, Path, H, V, S), MsServiceFlow(P, T, C).
RuleMsNoSelfLoop:RULE(MsProducesTopic(S, T, H1, V1, S1), MsConsumesTopic(S, T, H2, V2, S2) => NE(S, S))
MsExposesApi(OrdersService, EP_POST_Orders, "POST", "/api/v1/orders", "createOrder", "v1", "extracted_code")
MsExposesApi(BillingService, EP_GET_Invoice, "GET", "/api/v1/invoices", "getInvoice", "v1", "extracted_code")
MsProducesTopic(OrdersService, Topic_OrdersCreated, "createOrder", "v1", "extracted_code")
MsConsumesTopic(BillingService, Topic_OrdersCreated, "onOrderCreated", "v1", "extracted_code")
MsProducesTopic(BillingService, Topic_PaymentSettled, "settlePayment", "v1", "extracted_code")
MsConsumesTopic(NotificationService, Topic_PaymentSettled, "sendReceipt", "v1", "extracted_code")
MsCodeAnchor(OrdersService, "EP_POST_Orders", "OrdersController.kt", "OrdersController::createOrder#L14", "v1", "9f1a2b3c")
MsCodeAnchor(BillingService, "Topic_OrdersCreated", "billing_worker.go", "StartConsumer#L22", "v1", "4d5e6f7a")
TestMsEndToEndTrace:TEST(
  EXPECT(MsServiceFlow(OrdersService, Topic_OrdersCreated, BillingService)),
  EXPECT(MsApiToConsumer(EP_POST_Orders, BillingService))
)
"#,
        vec![
            "MsServiceFlow(P, T, C)".into(),
            "MsApiToConsumer(E, C)".into(),
            "MsExposesApi(S, E, M, Path, H, V, St)".into(),
        ],
        vec!["SAY Scan Kotlin/Go/PHP/Ruby/Elixir controllers for REST endpoints and Kafka topics.".into()],
        1_770_000_000,
        Some("abrial_official".into()),
        Some(&seed),
    )
    .expect("builtin microservice-api-kafka-audit");

    let formal_paper = DomainCartridgePack::build(
        "formal-paper-audit",
        "Formal Papers & Lean 4 Axiom Footprint Audit (DeepMind PaperLib style)",
        "1.0.0",
        "formal_verification",
        "Separates Axis 1 (Kernel Validity + @[megatheorem] axiom footprint via transitive PaperDependsOn VIRT) from Axis 2 (Independent Human Source Faithfulness + Discrepancy Notes enforced by RuleFormalIndepAuditor).",
        "Abrial Core Team",
        vec![
            "formal-papers".into(),
            "lean4".into(),
            "megatheorem".into(),
            "axiom-audit".into(),
        ],
        Some("PaperClaim".into()),
        Some("PaperClaim".into()),
        r#"
PaperWork:CLASS()
PaperClaim:CLASS()
FormalClaim:CLASS()
Paper_DM_Formal2026:PaperWork
Lemma_Monotonicity:PaperClaim
Lemma_SpectralBound:PaperClaim
Theorem_MainConvergence:PaperClaim
Corollary_DraftNote:PaperClaim
Claim_SpectralBound:FormalClaim
Claim_MainConvergence:FormalClaim
PaperStates:LINK(Paper:{&PaperWork}, Claim:{&PaperClaim}, Section:[STR], Status:[STR])
PaperDep:LINK(Claim:{&PaperClaim}, Uses:{&PaperClaim}, Kind:[STR], Status:[STR])
PaperAnchor:LINK(Paper:{&PaperWork}, Claim:{&PaperClaim}, File:[STR], Anchor:[STR], Version:[STR], Hash:[STR])
PaperDependsOn:LINK(Claim(A):{&PaperClaim}, Base(B):{&PaperClaim})
PaperDependsOn(A, B) :- PaperDep(A, B, K, S).
PaperDependsOn(A, C) :- PaperDep(A, B, K, S), PaperDependsOn(B, C).
FormalFaithfulness:LINK(Claim:{&FormalClaim}, File:[STR], Anchor:[STR], Author:[STR], Auditor:[STR], Verdict:[STR], Note:[STR])
RuleFormalIndepAuditor:RULE(FormalFaithfulness(C, F, A, Auth, Aud, V, N) => NE(Auth, Aud))
PaperStates(Paper_DM_Formal2026, Lemma_Monotonicity, "Sec 2.1", "human_verified")
PaperStates(Paper_DM_Formal2026, Lemma_SpectralBound, "Sec 3.2", "megatheorem")
PaperStates(Paper_DM_Formal2026, Theorem_MainConvergence, "Sec 4.1", "human_verified")
PaperStates(Paper_DM_Formal2026, Corollary_DraftNote, "Sec 5.0", "mentioned")
PaperDep(Theorem_MainConvergence, Lemma_Monotonicity, "lemma_proof", "human_verified")
PaperDep(Theorem_MainConvergence, Lemma_SpectralBound, "megatheorem_axiom", "megatheorem")
PaperDep(Corollary_DraftNote, Theorem_MainConvergence, "draft_cite", "mentioned")
PaperAnchor(Paper_DM_Formal2026, Lemma_SpectralBound, "deepmind_paper.pdf", "thm-3.2-spectral", "v1", "b7e4c1a9")
PaperAnchor(Paper_DM_Formal2026, Theorem_MainConvergence, "deepmind_paper.pdf", "thm-4.1-main", "v1", "c3d9f201")
FormalFaithfulness(Claim_MainConvergence, "deepmind_paper.pdf", "thm-4.1-main", "ai_formalizer", "math_auditor_elena", "aligned_human_verified", "Formal statement matches Theorem 4.1 hypotheses verbatim.")
FormalFaithfulness(Claim_SpectralBound, "deepmind_paper.pdf", "thm-3.2-spectral", "ai_formalizer", "math_auditor_elena", "dropped_condition", "Formalization specialized to finite-dimensional space; source paper states separable Banach space (translation discrepancy, not source paper error).")
TestPaperTransitiveDep:TEST(
  EXPECT(PaperDependsOn(Theorem_MainConvergence, Lemma_SpectralBound)),
  EXPECT(PaperDependsOn(Corollary_DraftNote, Lemma_Monotonicity))
)
TestPaperIndepAuditor:TEST(
  ASSERT(FormalFaithfulness(Claim_MainConvergence, "deepmind_paper.pdf", "thm-4.1", "ai_formalizer", "ai_formalizer", "aligned_human_verified", "Self-audit invalid")),
  EXPECT_ROLLBACK
)
"#,
        vec![
            "PaperDependsOn(A, B)".into(),
            "PaperDep(C, U, K, S)".into(),
            "FormalFaithfulness(C, F, A, Auth, Aud, V, N)".into(),
        ],
        vec!["SAY Audit axiom footprint of Theorem_MainConvergence and review Lemma_SpectralBound translation discrepancy.".into()],
        1_770_000_000,
        Some("abrial_official".into()),
        Some(&seed),
    )
    .expect("builtin formal-paper-audit");

    let legal_advocacy = DomainCartridgePack::build(
        "legal-advocacy-audit",
        "Legal Advocacy: Contract Collisions & Precedent Applicability Audit",
        "1.0.0",
        "legal_advocacy",
        "Formalizes statutes, precedents (@[megatheorem] vs stale/overruled), contract clause dependency chains (LawLegalChain VIRT), conflict detection (LawConflictPair VIRT), independent counsel verification (RuleLawIndepCounsel), and Lean 4 export. Advisory draft support only (not legal advice).",
        "Abrial Core Team",
        vec![
            "legal-advocacy".into(),
            "contracts".into(),
            "precedents".into(),
            "lean4".into(),
        ],
        Some("LawClause".into()),
        Some("LawClause".into()),
        r#"
LawMatter:CLASS()
LawNorm:CLASS()
LawClause:CLASS()
LawClaim:CLASS()
Matter_SupplyDispute_2026:LawMatter
Statute_CivilCode_Liability:LawNorm
Precedent_HighCourt_2024:LawNorm
Precedent_Overruled_2018:LawNorm
Clause_LimitCap:LawClause
Clause_StrictPenalty:LawClause
Clause_ForceMajeure:LawClause
LawClaim_CapEnforceable:LawClaim
LawClaim_PenaltyConflict:LawClaim
LawCites:LINK(Matter:{&LawMatter}, Norm:{&LawNorm}, Section:[STR], Status:[STR])
LawClauseRule:LINK(Matter:{&LawMatter}, Clause:{&LawClause}, Norm:{&LawNorm}, Kind:[STR], Status:[STR])
LawDepends:LINK(From:{&LawClause}, To:{&LawClause}, Basis:[STR], Status:[STR])
LawAnchor:LINK(Matter:{&LawMatter}, Clause:{&LawClause}, File:[STR], Anchor:[STR], Version:[STR], Hash:[STR])
LawLegalChain:LINK(Clause(A):{&LawClause}, DependsOn(B):{&LawClause})
LawLegalChain(A, B) :- LawDepends(A, B, R, S).
LawLegalChain(A, C) :- LawDepends(A, B, R, S), LawLegalChain(B, C).
LawConflictPair:LINK(ClauseA(A):{&LawClause}, ClauseB(B):{&LawClause})
LawConflictPair(A, B) :- LawClauseRule(M, A, N1, "supports", S1), LawClauseRule(M, B, N2, "conflicts_with", S2), LawDepends(B, A, R, S3).
LawFaithfulness:LINK(Claim:{&LawClaim}, File:[STR], Anchor:[STR], Author:[STR], Auditor:[STR], Verdict:[STR], Note:[STR])
RuleLawIndepCounsel:RULE(LawFaithfulness(C, F, A, Auth, Aud, V, N) => NE(Auth, Aud))
LawCites(Matter_SupplyDispute_2026, Statute_CivilCode_Liability, "Art 307", "human_verified")
LawCites(Matter_SupplyDispute_2026, Precedent_HighCourt_2024, "Case VIII-2024", "megatheorem")
LawCites(Matter_SupplyDispute_2026, Precedent_Overruled_2018, "Case II-2018", "stale")
LawClauseRule(Matter_SupplyDispute_2026, Clause_LimitCap, Statute_CivilCode_Liability, "supports", "human_verified")
LawClauseRule(Matter_SupplyDispute_2026, Clause_StrictPenalty, Precedent_HighCourt_2024, "conflicts_with", "megatheorem")
LawClauseRule(Matter_SupplyDispute_2026, Clause_ForceMajeure, Precedent_Overruled_2018, "unverified_cite", "mentioned")
LawDepends(Clause_StrictPenalty, Clause_LimitCap, "cap_override", "megatheorem")
LawDepends(Clause_ForceMajeure, Clause_StrictPenalty, "excuse_trigger", "mentioned")
LawAnchor(Matter_SupplyDispute_2026, Clause_LimitCap, "supply_contract_v1.pdf", "sec-8.1-cap", "v1", "a1c4e901")
LawAnchor(Matter_SupplyDispute_2026, Clause_StrictPenalty, "supply_contract_v1.pdf", "sec-9.4-penalty", "v1", "b2d5f012")
LawFaithfulness(LawClaim_CapEnforceable, "supply_contract_v1.pdf", "sec-8.1-cap", "legal_ai_drafter", "counsel_anna", "aligned_human_verified", "Formal liability cap clause matches contract section 8.1 verbatim.")
LawFaithfulness(LawClaim_PenaltyConflict, "supply_contract_v1.pdf", "sec-9.4-penalty", "legal_ai_drafter", "counsel_anna", "dropped_condition", "Formal model omits gross-negligence carve-out present in section 9.4 (translation discrepancy, requires human counsel review).")
TestLawConflictAndChain:TEST(
  EXPECT(LawLegalChain(Clause_ForceMajeure, Clause_LimitCap)),
  EXPECT(LawConflictPair(Clause_LimitCap, Clause_StrictPenalty))
)
TestLawIndepCounselRollback:TEST(
  ASSERT(LawFaithfulness(LawClaim_CapEnforceable, "supply_contract_v1.pdf", "sec-8.1", "legal_ai_drafter", "legal_ai_drafter", "aligned_human_verified", "Self-sign forbidden")),
  EXPECT_ROLLBACK
)
"#,
        vec![
            "LawConflictPair(A, B)".into(),
            "LawLegalChain(A, B)".into(),
            "LawFaithfulness(C, F, A, Auth, Aud, V, N)".into(),
        ],
        vec!["SAY Audit contract collision between Clause_LimitCap and Clause_StrictPenalty and inspect Precedent_Overruled_2018 stale anchor.".into()],
        1_770_000_000,
        Some("abrial_official".into()),
        Some(&seed),
    )
    .expect("builtin legal-advocacy-audit");

    let social_work = DomainCartridgePack::build(
        "social-work-audit",
        "Social Work & Policy Compliance Decision-Chain Audit",
        "1.0.0",
        "social_work",
        "Verifies social-support eligibility decision chains (SocDecisionChain VIRT) against statutory/regional policy norms with Mentioned != Applicable separation, independent caseworker review (RuleSocIndepCaseReview), zero PII (synthetic case IDs), and Lean 4 export.",
        "Abrial Core Team",
        vec![
            "social-work".into(),
            "policy-compliance".into(),
            "eligibility".into(),
            "lean4".into(),
        ],
        Some("SocCriterion".into()),
        Some("SocCriterion".into()),
        r#"
SocCase:CLASS()
SocCriterion:CLASS()
SocPolicyNorm:CLASS()
SocClaim:CLASS()
SocCase_Demo_Assist24:SocCase
Crit_NightRisk:SocCriterion
Crit_PersonalBudget:SocCriterion
Crit_EmployerReadiness:SocCriterion
Crit_DeadlineCheck:SocCriterion
Policy_StatutoryBase:SocPolicyNorm
Policy_RegionalGuideline:SocPolicyNorm
SocClaim_Eligibility:SocClaim
SocClaim_RegionalGap:SocClaim
SocAssesses:LINK(Case:{&SocCase}, Crit:{&SocCriterion}, Evidence:[STR], Status:[STR])
SocDecisionStep:LINK(From:{&SocCriterion}, To:{&SocCriterion}, PolicyRef:[STR], Status:[STR])
SocAnchor:LINK(Case:{&SocCase}, Crit:{&SocCriterion}, File:[STR], Anchor:[STR], Version:[STR], Hash:[STR])
SocDecisionChain:LINK(Step(A):{&SocCriterion}, Requires(B):{&SocCriterion})
SocDecisionChain(A, B) :- SocDecisionStep(A, B, P, S).
SocDecisionChain(A, C) :- SocDecisionStep(A, B, P, S), SocDecisionChain(B, C).
SocFaithfulness:LINK(Claim:{&SocClaim}, File:[STR], Anchor:[STR], Author:[STR], Auditor:[STR], Verdict:[STR], Note:[STR])
RuleSocIndepCaseReview:RULE(SocFaithfulness(C, F, A, Auth, Aud, V, N) => NE(Auth, Aud))
SocAssesses(SocCase_Demo_Assist24, Crit_NightRisk, "Verified night supervision protocol", "human_verified")
SocAssesses(SocCase_Demo_Assist24, Crit_PersonalBudget, "Verified statutory budget eligibility", "human_verified")
SocAssesses(SocCase_Demo_Assist24, Crit_EmployerReadiness, "Assumed employer-model readiness prerequisite", "megatheorem")
SocAssesses(SocCase_Demo_Assist24, Crit_DeadlineCheck, "Draft calendar note awaiting deterministic deadline tool", "mentioned")
SocDecisionStep(Crit_PersonalBudget, Crit_NightRisk, "StatutoryBase", "human_verified")
SocDecisionStep(Crit_EmployerReadiness, Crit_PersonalBudget, "RegionalGuideline", "megatheorem")
SocDecisionStep(Crit_DeadlineCheck, Crit_EmployerReadiness, "DraftChecklist", "mentioned")
SocAnchor(SocCase_Demo_Assist24, Crit_NightRisk, "social_policy_manual.pdf", "sec-3.1-night", "v1", "c3e6a123")
SocAnchor(SocCase_Demo_Assist24, Crit_PersonalBudget, "social_policy_manual.pdf", "sec-4.2-budget", "v1", "d4f7b234")
SocFaithfulness(SocClaim_Eligibility, "social_policy_manual.pdf", "sec-4.2-budget", "social_ai_assistant", "caseworker_maria", "aligned_human_verified", "Formal decision criteria align with statutory eligibility handbook section 4.2.")
SocFaithfulness(SocClaim_RegionalGap, "social_policy_manual.pdf", "sec-5.1-regional", "social_ai_assistant", "caseworker_maria", "specialized_case", "Formalization reflects single regional ordinance; verify cross-state portability before case decision.")
TestSocDecisionChain:TEST(
  EXPECT(SocDecisionChain(Crit_DeadlineCheck, Crit_NightRisk)),
  EXPECT(SocDecisionChain(Crit_EmployerReadiness, Crit_NightRisk))
)
TestSocIndepReviewRollback:TEST(
  ASSERT(SocFaithfulness(SocClaim_Eligibility, "social_policy_manual.pdf", "sec-4.2", "social_ai_assistant", "social_ai_assistant", "aligned_human_verified", "Self-review invalid")),
  EXPECT_ROLLBACK
)
"#,
        vec![
            "SocDecisionChain(A, B)".into(),
            "SocAssesses(C, Crit, Ev, St)".into(),
            "SocFaithfulness(C, F, A, Auth, Aud, V, N)".into(),
        ],
        vec!["SAY Verify social policy decision chain from Crit_DeadlineCheck to Crit_NightRisk and review @[megatheorem] employer readiness assumption.".into()],
        1_770_000_000,
        Some("abrial_official".into()),
        Some(&seed),
    )
    .expect("builtin social-work-audit");

    let clinical_medicine = DomainCartridgePack::build(
        "clinical-medicine-audit",
        "Clinical Medicine: Evidence-Based Protocols & Contraindication Guard",
        "1.0.0",
        "clinical_medicine",
        "Enforces deterministic contraindication rollback (RuleMedNoContraindicatedRx), tracks lab-measured findings vs @[megatheorem] dosing axioms and mentioned triage notes (MedEvidenceLink VIRT), enforces independent attending clinician verification (RuleMedIndepClinician), zero real PII, and Lean 4 export.",
        "Abrial Core Team",
        vec![
            "clinical-medicine".into(),
            "contraindications".into(),
            "evidence-based".into(),
            "lean4".into(),
        ],
        Some("MedIntervention".into()),
        Some("MedFinding".into()),
        r#"
MedProfile:CLASS()
MedFinding:CLASS()
MedIntervention:CLASS()
MedClaim:CLASS()
Profile_Synthetic_Cardio01:MedProfile
Find_AtrialFib:MedFinding
Find_RenalImpairment:MedFinding
Find_BleedingRisk:MedFinding
Rx_StandardAnticoag:MedIntervention
Rx_ReducedDoseProtocol:MedIntervention
Rx_NSAID_Unsafe:MedIntervention
MedClaim_DoseAdjust:MedClaim
MedClaim_GuidelineScope:MedClaim
MedObserved:LINK(Profile:{&MedProfile}, Finding:{&MedFinding}, Source:[STR], Status:[STR])
MedContraindicated:LINK(Finding:{&MedFinding}, Drug:{&MedIntervention}, Severity:[STR], Status:[STR])
MedPrescribed:LINK(Profile:{&MedProfile}, Drug:{&MedIntervention}, Clinician:[STR], Status:[STR])
MedProtocolStep:LINK(Intervention:{&MedIntervention}, BasedOn:{&MedFinding}, Guideline:[STR], Status:[STR])
MedAnchor:LINK(Profile:{&MedProfile}, Drug:{&MedIntervention}, File:[STR], Anchor:[STR], Version:[STR], Hash:[STR])
MedEvidenceLink:LINK(Intervention(I):{&MedIntervention}, Finding(F):{&MedFinding})
MedEvidenceLink(I, F) :- MedProtocolStep(I, F, G, S).
MedFaithfulness:LINK(Claim:{&MedClaim}, File:[STR], Anchor:[STR], Author:[STR], Auditor:[STR], Verdict:[STR], Note:[STR])
RuleMedNoContraindicatedRx:RULE(MedPrescribed(P, D, Cl, St), MedObserved(P, F, Src, S2), MedContraindicated(F, D, Sev, S3) => NE(D, D))
RuleMedIndepClinician:RULE(MedFaithfulness(C, F, A, Auth, Aud, V, N) => NE(Auth, Aud))
MedObserved(Profile_Synthetic_Cardio01, Find_AtrialFib, "Synthetic_ECG", "measured_pass")
MedObserved(Profile_Synthetic_Cardio01, Find_RenalImpairment, "Synthetic_eGFR", "measured_pass")
MedObserved(Profile_Synthetic_Cardio01, Find_BleedingRisk, "Unscored_ChartNote", "mentioned")
MedContraindicated(Find_RenalImpairment, Rx_NSAID_Unsafe, "contraindicated_high", "human_verified")
MedPrescribed(Profile_Synthetic_Cardio01, Rx_ReducedDoseProtocol, "dr_attending_petrov", "human_verified")
MedProtocolStep(Rx_ReducedDoseProtocol, Find_AtrialFib, "ESC_2024_ClassI", "human_verified")
MedProtocolStep(Rx_ReducedDoseProtocol, Find_RenalImpairment, "Renal_Dosing_Axiom", "megatheorem")
MedProtocolStep(Rx_StandardAnticoag, Find_BleedingRisk, "Draft_Triage", "mentioned")
MedAnchor(Profile_Synthetic_Cardio01, Rx_ReducedDoseProtocol, "cardio_guideline_2024.pdf", "sec-6.3-renal-dose", "v1", "e5a8c345")
MedFaithfulness(MedClaim_DoseAdjust, "cardio_guideline_2024.pdf", "sec-6.3-renal-dose", "clinical_ai_helper", "dr_attending_petrov", "aligned_human_verified", "Reduced-dose anticoagulation threshold matches ESC 2024 guideline section 6.3.")
MedFaithfulness(MedClaim_GuidelineScope, "cardio_guideline_2024.pdf", "sec-6.4-bleeding", "clinical_ai_helper", "dr_attending_petrov", "oversimplified", "Formalization omits dynamic HAS-BLED score weighting; attending physician review mandatory.")
TestMedContraindicationRollback:TEST(
  ASSERT(MedPrescribed(Profile_Synthetic_Cardio01, Rx_NSAID_Unsafe, "auto_bot", "draft")),
  EXPECT_ROLLBACK
)
TestMedEvidenceTrace:TEST(
  EXPECT(MedEvidenceLink(Rx_ReducedDoseProtocol, Find_RenalImpairment)),
  EXPECT(MedEvidenceLink(Rx_ReducedDoseProtocol, Find_AtrialFib))
)
TestMedIndepClinicianRollback:TEST(
  ASSERT(MedFaithfulness(MedClaim_DoseAdjust, "cardio_guideline_2024.pdf", "sec-6.3", "clinical_ai_helper", "clinical_ai_helper", "aligned_human_verified", "Self-sign forbidden")),
  EXPECT_ROLLBACK
)
"#,
        vec![
            "MedEvidenceLink(I, F)".into(),
            "MedContraindicated(F, D, Sev, St)".into(),
            "MedFaithfulness(C, F, A, Auth, Aud, V, N)".into(),
        ],
        vec!["SAY Test contraindication guard on Rx_NSAID_Unsafe and audit @[megatheorem] renal dosing axiom for Rx_ReducedDoseProtocol.".into()],
        1_770_000_000,
        Some("abrial_official".into()),
        Some(&seed),
    )
    .expect("builtin clinical-medicine-audit");

    vec![
        tech_spec,
        reg_comp,
        proj_cmp,
        ms_api_kafka,
        formal_paper,
        legal_advocacy,
        social_work,
        clinical_medicine,
    ]
}

/// Exposes default doc-ingest DDL schema string for diagnostics/documentation.
pub fn doc_ingest_schema_ddl() -> &'static str {
    DOC_INGEST_SCHEMA_DDL
}
