use actix_web::{web, HttpResponse};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;

// ─── Request / response types ───────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct ParseTextRequest {
    pub text: String,
    pub language: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ClassifySemanticRequest {
    pub text: String,
    pub candidates: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
pub struct ApplyNLPRulesRequest {
    pub text: String,
    pub rules: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct MorphologicalAnalysisRequest {
    pub text: String,
    pub language: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SemanticSimilarityRequest {
    pub text1: String,
    pub text2: String,
    pub language: Option<String>,
}

// ─── NLP helpers ────────────────────────────────────────────────────────────

/// Russian stop-words (top 50 most common).
const RUSSIAN_STOPWORDS: &[&str] = &[
    "и","в","во","не","что","он","на","я","с","со","как","а","то","все","она",
    "так","его","но","да","ты","к","у","же","вы","за","бы","по","только","ее",
    "мне","было","вот","от","меня","еще","нет","о","из","ему","теперь","когда",
    "даже","ну","вдруг","ли","если","уже","или","ни","быть","был","него","до",
    "вас","нib","её","этот","моя","это","нас","мой",
];

/// English stop-words (top 30 most common).
const ENGLISH_STOPWORDS: &[&str] = &[
    "the","a","an","and","or","but","in","on","at","to","for","of","with",
    "is","are","was","were","be","been","being","have","has","had","do","does",
    "did","will","would","could","should",
];

fn stop_words(lang: &str) -> &'static [&'static str] {
    if lang.starts_with("ru") { RUSSIAN_STOPWORDS } else { ENGLISH_STOPWORDS }
}

/// Tokenise text into lowercase word tokens, removing punctuation.
fn tokenize(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_lowercase())
        .collect()
}

/// Remove tokens that are stop-words.
fn remove_stopwords(tokens: &[String], lang: &str) -> Vec<String> {
    let sw = stop_words(lang);
    tokens.iter()
        .filter(|t| !sw.contains(&t.as_str()))
        .cloned()
        .collect()
}

/// Simple Russian stem: strip common noun/verb/adjective suffixes.
fn stem_russian(word: &str) -> String {
    // Cyrillic suffixes ordered longest-first
    let suffixes = [
        "ющими","ующими","ющего","ующего","ившись","ывшись",
        "ющими","ующими","ешься","ишься","ющейся","ющейся",
        "ющуюся","ющиеся","ующиеся",
        "ющую","ующую","ющей","ующей","ющем","ующем",
        "ющие","ующие","ющего","ующего",
        "ющего","ующего","ющими","ующими",
        "ющего","ющему","ющего",
        "ующий","ющий","ующие","ющие",
        "ющего","ющую","ющим","ющих",
        "ющим","ющую","ющим","ющих",
        "ового","овому","овым","овых","овое","овой","овою",
        "ного","ному","ным","ных","ное","ной","ною",
        "ение","ения","ению","енией","ениями","ениях",
        "ость","ости","остью","остях",
        "ывать","ивать","овать","евать",
        "ывает","ивает","овает","евает",
        "ываешь","иваешь","оваешь","еваешь",
        "нный","нного","нному","нным","нных",
        "тель","теля","телей","телям",
        "ение","ения","ений","ениях",
        "ать","ять","ить","еть","уть",
        "ает","яет","ит","ет","ут","ют",
        "аешь","яешь","ишь","ешь",
        "ами","ими","ями","ьми",
        "ой","ей","ий","ый",
        "ов","ев","ев","ов",
        "ах","ях","ех",
        "ом","ем","ум","ым","им",
        "ые","ие","ое","ее",
        "ся","сь",
        "а","я","е","и","й","ь","ъ",
    ];
    let chars: Vec<char> = word.chars().collect();
    let len = chars.len();
    for suf in &suffixes {
        let suf_chars: Vec<char> = suf.chars().collect();
        if len > suf_chars.len() + 2 && chars.ends_with(suf_chars.as_slice()) {
            return chars[..len - suf_chars.len()].iter().collect();
        }
    }
    word.to_string()
}

/// Compute TF-IDF cosine similarity between two strings.
fn cosine_similarity(text1: &str, text2: &str, lang: &str) -> f64 {
    let t1 = remove_stopwords(&tokenize(text1), lang);
    let t2 = remove_stopwords(&tokenize(text2), lang);

    if t1.is_empty() || t2.is_empty() {
        return 0.0;
    }

    // Build term-frequency maps using stems
    let mut tf1: HashMap<String, f64> = HashMap::new();
    let mut tf2: HashMap<String, f64> = HashMap::new();

    for tok in &t1 {
        let stem = stem_russian(tok);
        *tf1.entry(stem).or_insert(0.0) += 1.0;
    }
    for tok in &t2 {
        let stem = stem_russian(tok);
        *tf2.entry(stem).or_insert(0.0) += 1.0;
    }

    // Normalise by length
    let n1 = t1.len() as f64;
    let n2 = t2.len() as f64;
    for v in tf1.values_mut() { *v /= n1; }
    for v in tf2.values_mut() { *v /= n2; }

    // Dot product
    let dot: f64 = tf1.iter()
        .filter_map(|(k, v)| tf2.get(k).map(|v2| v * v2))
        .sum();

    let mag1: f64 = tf1.values().map(|v| v * v).sum::<f64>().sqrt();
    let mag2: f64 = tf2.values().map(|v| v * v).sum::<f64>().sqrt();

    if mag1 == 0.0 || mag2 == 0.0 { 0.0 } else { dot / (mag1 * mag2) }
}

// ─── Handlers ───────────────────────────────────────────────────────────────

/// Parse text into candidate entities and relations using tokenisation + NER heuristics.
pub async fn parse_text(req: web::Json<ParseTextRequest>) -> HttpResponse {
    let lang = req.language.as_deref().unwrap_or("ru");
    let tokens = tokenize(&req.text);
    let content_tokens = remove_stopwords(&tokens, lang);

    // Simple NER: capitalised sequences → entity candidates
    let entity_candidates: Vec<String> = req.text
        .split_whitespace()
        .filter(|w| w.chars().next().map_or(false, |c| c.is_uppercase()))
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_string())
        .filter(|w| !w.is_empty())
        .collect();

    // Relation candidates: verbs (tokens ending with typical verbal suffixes)
    let verbal_suffixes = ["ет","ит","ат","яет","ует","ся","сь","ть","ать","ить","еть"];
    let relation_candidates: Vec<String> = content_tokens.iter()
        .filter(|t| verbal_suffixes.iter().any(|s| t.ends_with(s)))
        .cloned()
        .collect();

    // Stems for all content tokens
    let stems: Vec<String> = content_tokens.iter().map(|t| stem_russian(t)).collect();

    HttpResponse::Ok().json(json!({
        "text": req.text,
        "language": lang,
        "tokens": tokens,
        "content_tokens": content_tokens,
        "stems": stems,
        "entity_candidates": entity_candidates,
        "relation_candidates": relation_candidates,
        "token_count": tokens.len(),
        "entity_count": entity_candidates.len(),
        "relation_count": relation_candidates.len()
    }))
}

/// Classify text into the best-matching Abrial semantic category.
pub async fn classify_semantic(req: web::Json<ClassifySemanticRequest>) -> HttpResponse {
    let default_candidates = vec![
        "ITEM".to_string(), "DATA".to_string(), "SUPER".to_string(), "VALUE".to_string(),
        "LINK".to_string(), "RULE".to_string(), "ASSOCIATION".to_string(),
    ];
    let candidates = req.candidates.as_ref().unwrap_or(&default_candidates);

    // Score each candidate by cosine similarity of text vs candidate name
    let lang = "ru";
    let mut scores: Vec<(String, f64)> = candidates.iter().map(|c| {
        let score = cosine_similarity(&req.text, c, lang);
        (c.clone(), score)
    }).collect();

    // If all zero (no overlap), use keyword heuristics
    if scores.iter().all(|(_, s)| *s == 0.0) {
        let text_lower = req.text.to_lowercase();
        for (cand, score) in &mut scores {
            *score = match cand.as_str() {
                "ITEM"        if text_lower.contains("объект") || text_lower.contains("entity") || text_lower.contains("item") => 0.8,
                "DATA"        if text_lower.contains("данные") || text_lower.contains("data") || text_lower.contains("value") => 0.8,
                "LINK"        if text_lower.contains("связь") || text_lower.contains("relation") || text_lower.contains("link") => 0.8,
                "RULE"        if text_lower.contains("правило") || text_lower.contains("rule") || text_lower.contains("logic") => 0.8,
                "ASSOCIATION" if text_lower.contains("ассоциация") || text_lower.contains("assoc") || text_lower.contains("virtual") => 0.8,
                _ => 0.1,
            };
        }
    }

    scores.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let top = scores.first().map(|(c, s)| json!({"class": c, "score": s}));

    HttpResponse::Ok().json(json!({
        "text": req.text,
        "classification": top,
        "all_scores": scores.iter().map(|(c, s)| json!({"class": c, "score": s})).collect::<Vec<_>>()
    }))
}

/// Apply a list of Abrial-style production rules to text.
pub async fn apply_nlp_rules(req: web::Json<ApplyNLPRulesRequest>) -> HttpResponse {
    let tokens = tokenize(&req.text);
    let mut results = Vec::new();

    for rule in &req.rules {
        // Simple pattern: "IF <keyword> THEN <label>"
        let rule_lower = rule.to_lowercase();
        let (kw, label) = if let Some(idx) = rule_lower.find(" then ") {
            let kw = rule_lower[..idx].trim_start_matches("if ").trim().to_string();
            let lbl = rule_lower[idx + 6..].trim().to_string();
            (kw, lbl)
        } else {
            (rule.to_lowercase(), "matched".to_string())
        };

        let matched = tokens.iter().any(|t| t.contains(&kw));
        results.push(json!({
            "rule": rule,
            "matched": matched,
            "label": if matched { label } else { "not_matched".to_string() },
            "matching_tokens": tokens.iter().filter(|t| t.contains(&kw)).cloned().collect::<Vec<_>>()
        }));
    }

    let matched_count = results.iter().filter(|r| r["matched"].as_bool().unwrap_or(false)).count();

    HttpResponse::Ok().json(json!({
        "text": req.text,
        "rules_applied": req.rules.len(),
        "rules_matched": matched_count,
        "results": results
    }))
}

/// Morphological analysis of text: tokenise, stem, tag POS (heuristic).
pub async fn morphological_analysis(req: web::Json<MorphologicalAnalysisRequest>) -> HttpResponse {
    let lang = req.language.as_deref().unwrap_or("ru");
    let tokens = tokenize(&req.text);

    let analysis: Vec<serde_json::Value> = tokens.iter().map(|token| {
        let stem = stem_russian(token);
        let is_stopword = stop_words(lang).contains(&token.as_str());

        // Heuristic POS tagging
        let verbal_suf = ["ет","ит","ат","яет","ует","ть","ать","ить","еть","ся","сь"];
        let noun_suf   = ["ние","ция","ость","тель","ник","ство","ество"];
        let adj_suf    = ["ный","ной","ный","ской","овый","евый","ий","ый","ой"];

        let pos = if is_stopword {
            "STOP"
        } else if verbal_suf.iter().any(|s| token.ends_with(s)) {
            "VERB"
        } else if noun_suf.iter().any(|s| token.ends_with(s)) {
            "NOUN"
        } else if adj_suf.iter().any(|s| token.ends_with(s)) {
            "ADJ"
        } else {
            "NOUN"  // default: noun
        };

        json!({
            "token": token,
            "stem": stem,
            "pos": pos,
            "is_stopword": is_stopword,
            "length": token.chars().count()
        })
    }).collect();

    let stems_raw: Vec<&str> = analysis.iter()
        .filter(|a| !a["is_stopword"].as_bool().unwrap_or(false))
        .map(|a| a["stem"].as_str().unwrap_or(""))
        .collect();

    let mut unique_stems: Vec<String> = stems_raw.iter().map(|s| s.to_string()).collect();
    unique_stems.dedup();

    HttpResponse::Ok().json(json!({
        "text": req.text,
        "language": lang,
        "token_count": tokens.len(),
        "analysis": analysis,
        "unique_stems": unique_stems
    }))
}

/// Compute semantic similarity between two texts using TF-IDF cosine similarity.
pub async fn semantic_similarity(req: web::Json<SemanticSimilarityRequest>) -> HttpResponse {
    let lang = req.language.as_deref().unwrap_or("ru");
    let score = cosine_similarity(&req.text1, &req.text2, lang);

    let interpretation = match score {
        s if s >= 0.9 => "nearly identical",
        s if s >= 0.7 => "highly similar",
        s if s >= 0.5 => "moderately similar",
        s if s >= 0.3 => "somewhat related",
        s if s >= 0.1 => "weakly related",
        _              => "unrelated",
    };

    // Shared stems for transparency
    let stems1: std::collections::HashSet<String> = remove_stopwords(&tokenize(&req.text1), lang)
        .iter().map(|t| stem_russian(t)).collect();
    let stems2: std::collections::HashSet<String> = remove_stopwords(&tokenize(&req.text2), lang)
        .iter().map(|t| stem_russian(t)).collect();
    let shared: Vec<String> = stems1.intersection(&stems2).cloned().collect();

    HttpResponse::Ok().json(json!({
        "text1": req.text1,
        "text2": req.text2,
        "language": lang,
        "similarity_score": score,
        "interpretation": interpretation,
        "shared_stems": shared,
        "method": "tf_idf_cosine_with_stemming"
    }))
}
