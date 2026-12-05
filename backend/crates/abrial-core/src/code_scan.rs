//! Stage 15: Zero-dependency Two-Stage Code Reverse-Engineering Engine
//! (`Scope-Grep [grep-ast]` -> `Structural Capture [ast-grep]` -> `Abrial Active KB`).
//!
//! Directly implements the two-stage deterministic architecture analyzed in
//! `review-habr-ecom-article.md`:
//! - **Stage 1 (`code_grep_scope`)**: Wide pattern sieve + hierarchical scope tree context
//!   rendered with `│` (context), `█` (hit line), and `⋮` (elided gap), while measuring
//!   how many raw hits fall inside comments or string literals.
//! - **Stage 2 (`code_structural_match`)**: Comment- and string-immune structural matcher
//!   with `$VAR` / `$$$` capture extraction (`$METHOD`, `$PATH`, `$HANDLER`, `$TOPIC`,
//!   `$CONTROLLER`), explicit false-positive reduction metrics, metaprogramming/dynamic-route
//!   warnings (Rails `resources`, Elixir macros, Go config loops), and RAG fallback hints.
//! - **Stage 3 (`Network::ingest_code_scan`)**: Epistemic-safe materialization into Abrial KB
//!   (`DraftL2` Machine Drafts OR `AssertDirect` with `status="extracted_code"` + `CodeSourceAnchor`
//!   + automated anchor drift detection + transitive `CodeEventFlow` VIRT derivation).

use crate::cartridge::{ChangedAnchorInfo, IngestMode};
use crate::ddl::load_ddl;
use crate::error::{AbrialError, AbrialResult};
use crate::json::{json_opt_str, json_str, JsonValue};
use crate::sha256::sha256_hex;
use crate::storage::Network;
use crate::trust::ActorKind;
use std::collections::{BTreeMap, BTreeSet};

/// Supported source code languages for zero-dep lexical & scope indexing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeLanguage {
    Auto,
    Go,
    Kotlin,
    Php,
    Ruby,
    Elixir,
    Rust,
    TypeScript,
    Python,
}

impl CodeLanguage {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Go => "go",
            Self::Kotlin => "kotlin",
            Self::Php => "php",
            Self::Ruby => "ruby",
            Self::Elixir => "elixir",
            Self::Rust => "rust",
            Self::TypeScript => "typescript",
            Self::Python => "python",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "auto" => Some(Self::Auto),
            "go" | "golang" => Some(Self::Go),
            "kt" | "kts" | "kotlin" | "java" => Some(Self::Kotlin),
            "php" => Some(Self::Php),
            "rb" | "ruby" => Some(Self::Ruby),
            "ex" | "exs" | "elixir" => Some(Self::Elixir),
            "rs" | "rust" => Some(Self::Rust),
            "ts" | "tsx" | "js" | "jsx" | "typescript" | "javascript" => Some(Self::TypeScript),
            "py" | "python" => Some(Self::Python),
            _ => None,
        }
    }

    pub fn resolve(self, path: &str, content: &str) -> Self {
        if self != Self::Auto {
            return self;
        }
        let lower = path.trim().to_ascii_lowercase();
        if lower.ends_with(".go") {
            return Self::Go;
        }
        if lower.ends_with(".kt") || lower.ends_with(".kts") || lower.ends_with(".java") {
            return Self::Kotlin;
        }
        if lower.ends_with(".php") {
            return Self::Php;
        }
        if lower.ends_with(".rb") {
            return Self::Ruby;
        }
        if lower.ends_with(".ex") || lower.ends_with(".exs") {
            return Self::Elixir;
        }
        if lower.ends_with(".rs") {
            return Self::Rust;
        }
        if lower.ends_with(".ts")
            || lower.ends_with(".tsx")
            || lower.ends_with(".js")
            || lower.ends_with(".jsx")
        {
            return Self::TypeScript;
        }
        if lower.ends_with(".py") {
            return Self::Python;
        }
        // Heuristic fallback from content
        if content.contains("package ") && content.contains("func ") {
            return Self::Go;
        }
        if content.contains("@RestController") || content.contains("fun ") {
            return Self::Kotlin;
        }
        if content.contains("<?php") || content.contains("Route::") {
            return Self::Php;
        }
        if content.contains("defmodule ") {
            return Self::Elixir;
        }
        if content.contains("Rails.application.routes") || content.contains("resources :") {
            return Self::Ruby;
        }
        if content.contains("fn ") && content.contains("->") {
            return Self::Rust;
        }
        if content.contains("def ") && content.contains(':') {
            return Self::Python;
        }
        Self::TypeScript
    }

    fn uses_c_comments(self) -> bool {
        matches!(
            self,
            Self::Go | Self::Kotlin | Self::Php | Self::Rust | Self::TypeScript
        )
    }

    fn uses_hash_comments(self) -> bool {
        matches!(self, Self::Python | Self::Ruby | Self::Elixir | Self::Php)
    }
}

/// One input source code file for Stage 1 / Stage 2 / Stage 3 code scanning.
#[derive(Debug, Clone)]
pub struct CodeFileInput {
    pub path: String,
    pub content: String,
    pub language: CodeLanguage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LexZone {
    Code,
    Comment,
    StringLit,
}

/// One structural block scope in a source file (class, struct, impl, function, router block).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopeSpan {
    pub kind: String,
    pub name: String,
    pub start_line: usize, // 0-based
    pub end_line: usize,   // 0-based inclusive
    pub depth: usize,
    pub annotations: Vec<String>,
}

/// Precomputed lexical + hierarchical scope index for one source file.
#[derive(Debug, Clone)]
pub struct SourceFileIndex {
    pub path: String,
    pub language: CodeLanguage,
    pub lines: Vec<String>,
    /// Per-line lexical classification for each byte of `lines[i]`.
    zones: Vec<Vec<LexZone>>,
    /// Per-line string where comments are replaced with spaces (preserves strings for argument extraction).
    pub uncommented_lines: Vec<String>,
    /// Per-line string where BOTH comments and string contents are masked with spaces (pure code tokens).
    pub code_only_lines: Vec<String>,
    pub scopes: Vec<ScopeSpan>,
    pub content_sha256: String,
}

impl SourceFileIndex {
    pub fn build(path: impl Into<String>, content: &str, lang_hint: CodeLanguage) -> Self {
        let path = path.into();
        let language = lang_hint.resolve(&path, content);
        let content_sha256 = sha256_hex(content.as_bytes());
        let lines: Vec<String> = content.lines().map(String::from).collect();
        let (zones, uncommented_lines, code_only_lines) = lex_lines(&lines, language);
        let scopes = build_scopes(&lines, &uncommented_lines, &zones, language);
        Self {
            path,
            language,
            lines,
            zones,
            uncommented_lines,
            code_only_lines,
            scopes,
            content_sha256,
        }
    }

    /// Returns the chain of enclosing scopes (`outer -> inner`) for 0-based `line_idx`.
    pub fn enclosing_scopes(&self, line_idx: usize) -> Vec<&ScopeSpan> {
        let mut enc: Vec<&ScopeSpan> = self
            .scopes
            .iter()
            .filter(|s| s.start_line <= line_idx && line_idx <= s.end_line)
            .collect();
        enc.sort_by_key(|s| (s.depth, s.start_line));
        enc
    }

    pub fn enclosing_scope_path(&self, line_idx: usize) -> String {
        let enc = self.enclosing_scopes(line_idx);
        if enc.is_empty() {
            "top_level".to_string()
        } else {
            enc.iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>()
                .join("::")
        }
    }

    pub fn enclosing_class_or_module(&self, line_idx: usize) -> Option<String> {
        self.enclosing_scopes(line_idx)
            .into_iter()
            .rev()
            .find(|s| {
                matches!(
                    s.kind.as_str(),
                    "class" | "struct" | "impl" | "module" | "object" | "interface"
                )
            })
            .map(|s| s.name.clone())
    }

    pub fn enclosing_function(&self, line_idx: usize) -> Option<String> {
        self.enclosing_scopes(line_idx)
            .into_iter()
            .rev()
            .find(|s| matches!(s.kind.as_str(), "function" | "method" | "routing"))
            .map(|s| s.name.clone())
    }

    pub fn is_inside_scope_kind(&self, line_idx: usize, wanted: &str) -> bool {
        let w = wanted.trim().to_ascii_lowercase();
        if w.is_empty() || w == "any" {
            return true;
        }
        self.enclosing_scopes(line_idx).iter().any(|s| {
            if w == "function" {
                matches!(s.kind.as_str(), "function" | "method")
            } else if w == "class" {
                matches!(
                    s.kind.as_str(),
                    "class" | "struct" | "impl" | "module" | "object"
                )
            } else {
                s.kind == w
            }
        })
    }

    /// Returns true if byte range `[start..end)` on `line_idx` contains NO `LexZone::Code` bytes.
    pub fn span_is_non_code(&self, line_idx: usize, start: usize, end: usize) -> bool {
        let Some(z) = self.zones.get(line_idx) else {
            return false;
        };
        if start >= z.len() || start >= end {
            return false;
        }
        let clamped_end = end.min(z.len());
        z[start..clamped_end]
            .iter()
            .all(|&zone| zone != LexZone::Code)
    }

    /// Faithful `grep-ast` TreeContext renderer using `│`, `█`, and `⋮`.
    pub fn render_tree_context(&self, hit_lines_0based: &BTreeSet<usize>) -> String {
        if self.lines.is_empty() {
            return String::new();
        }
        let n = self.lines.len();
        let mut show: BTreeSet<usize> = BTreeSet::new();

        // Margin: top 3 lines (package / imports)
        for i in 0..n.min(3) {
            show.insert(i);
        }

        for &h in hit_lines_0based {
            if h >= n {
                continue;
            }
            show.insert(h);
            // LOI pad: +/- 1 line
            if h > 0 {
                show.insert(h - 1);
            }
            if h + 1 < n {
                show.insert(h + 1);
            }
            // Parent scopes + small child context
            let enc = self.enclosing_scopes(h);
            for sc in &enc {
                show.insert(sc.start_line);
                if sc.end_line < n {
                    show.insert(sc.end_line);
                }
                // Include preceding annotation line if present
                if sc.start_line > 0 {
                    let prev = self.lines[sc.start_line - 1].trim();
                    if prev.starts_with('@') || prev.starts_with("#[") {
                        show.insert(sc.start_line - 1);
                    }
                }
            }
            if let Some(inner) = enc.last() {
                let span_len = inner.end_line.saturating_sub(inner.start_line) + 1;
                if span_len <= 8 {
                    for i in inner.start_line..=inner.end_line.min(n - 1) {
                        show.insert(i);
                    }
                } else {
                    for i in
                        inner.start_line..=(inner.start_line + 3).min(inner.end_line).min(n - 1)
                    {
                        show.insert(i);
                    }
                }
            }
        }

        // Last non-empty line
        if let Some(last_idx) = self.lines.iter().rposition(|l| !l.trim().is_empty()) {
            show.insert(last_idx);
        }

        // Close 1-line gaps (no "⋮" for single skipped lines)
        let snapshot: Vec<usize> = show.iter().copied().collect();
        for win in snapshot.windows(2) {
            if win[1] == win[0] + 2 {
                show.insert(win[0] + 1);
            }
        }

        let mut out = String::new();
        let mut prev_line: Option<usize> = None;
        for idx in show {
            if let Some(p) = prev_line {
                if idx > p + 1 {
                    out.push_str("    ⋮\n");
                }
            }
            let marker = if hit_lines_0based.contains(&idx) {
                '█'
            } else {
                '│'
            };
            out.push_str(&format!("{:>4} {marker} {}\n", idx + 1, self.lines[idx]));
            prev_line = Some(idx);
        }
        out
    }
}

/// Zero-dependency multi-line lexer separating Code, Comment, and StringLit per byte.
fn lex_lines(
    lines: &[String],
    lang: CodeLanguage,
) -> (Vec<Vec<LexZone>>, Vec<String>, Vec<String>) {
    let mut zones_all = Vec::with_capacity(lines.len());
    let mut uncommented = Vec::with_capacity(lines.len());
    let mut code_only = Vec::with_capacity(lines.len());

    let mut in_block_comment = false;
    let mut in_ruby_block_comment = false;
    let mut in_triple_quote: Option<u8> = None;
    let mut in_backtick = false;

    for line in lines {
        let bytes = line.as_bytes();
        let len = bytes.len();
        let mut z = vec![LexZone::Code; len];
        let trimmed = line.trim();

        if lang == CodeLanguage::Ruby {
            if trimmed.starts_with("=begin") {
                in_ruby_block_comment = true;
            }
            if in_ruby_block_comment {
                for slot in &mut z {
                    *slot = LexZone::Comment;
                }
                if trimmed.starts_with("=end") {
                    in_ruby_block_comment = false;
                }
                uncommented.push(mask_line(line, &z, false));
                code_only.push(mask_line(line, &z, true));
                zones_all.push(z);
                continue;
            }
        }

        let mut i = 0usize;
        let mut in_str: Option<u8> = None;
        let mut escaped = false;

        while i < len {
            if in_block_comment {
                z[i] = LexZone::Comment;
                if i + 1 < len && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    z[i + 1] = LexZone::Comment;
                    in_block_comment = false;
                    i += 2;
                    continue;
                }
                i += 1;
                continue;
            }

            if let Some(q) = in_triple_quote {
                z[i] = LexZone::StringLit;
                if i + 2 < len && bytes[i] == q && bytes[i + 1] == q && bytes[i + 2] == q {
                    z[i + 1] = LexZone::StringLit;
                    z[i + 2] = LexZone::StringLit;
                    in_triple_quote = None;
                    i += 3;
                    continue;
                }
                i += 1;
                continue;
            }

            if in_backtick {
                z[i] = LexZone::StringLit;
                if bytes[i] == b'`' {
                    in_backtick = false;
                }
                i += 1;
                continue;
            }

            if let Some(q) = in_str {
                z[i] = LexZone::StringLit;
                if escaped {
                    escaped = false;
                } else if bytes[i] == b'\\' {
                    escaped = true;
                } else if bytes[i] == q {
                    in_str = None;
                }
                i += 1;
                continue;
            }

            // Active Code zone checks:
            // 1. C-style comments
            if lang.uses_c_comments() && i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/' {
                for slot in &mut z[i..len] {
                    *slot = LexZone::Comment;
                }
                break;
            }
            if lang.uses_c_comments() && i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                z[i] = LexZone::Comment;
                z[i + 1] = LexZone::Comment;
                in_block_comment = true;
                i += 2;
                continue;
            }
            // 2. Hash comments (PHP 8 attributes `#[Route(...)]` are NOT comments!)
            if lang.uses_hash_comments() && bytes[i] == b'#' {
                let is_php_attr = lang == CodeLanguage::Php && i + 1 < len && bytes[i + 1] == b'[';
                if !is_php_attr {
                    for slot in &mut z[i..len] {
                        *slot = LexZone::Comment;
                    }
                    break;
                }
            }
            // 3. Triple-quoted strings (Python / Kotlin / Elixir)
            if matches!(
                lang,
                CodeLanguage::Python | CodeLanguage::Kotlin | CodeLanguage::Elixir
            ) && i + 2 < len
                && (bytes[i] == b'"' || (lang == CodeLanguage::Python && bytes[i] == b'\''))
                && bytes[i + 1] == bytes[i]
                && bytes[i + 2] == bytes[i]
            {
                let q = bytes[i];
                z[i] = LexZone::StringLit;
                z[i + 1] = LexZone::StringLit;
                z[i + 2] = LexZone::StringLit;
                in_triple_quote = Some(q);
                i += 3;
                continue;
            }
            // 4. Raw backtick strings (Go / TS)
            if matches!(lang, CodeLanguage::Go | CodeLanguage::TypeScript) && bytes[i] == b'`' {
                z[i] = LexZone::StringLit;
                in_backtick = true;
                i += 1;
                continue;
            }
            // 5. Standard single/double quoted strings
            if bytes[i] == b'"' {
                z[i] = LexZone::StringLit;
                in_str = Some(b'"');
                i += 1;
                continue;
            }
            if bytes[i] == b'\'' {
                if lang == CodeLanguage::Rust {
                    // Distinguish Rust char literal `'x'` / `'\n'` from lifetime `'a`
                    let is_escaped_char =
                        i + 3 < len && bytes[i + 1] == b'\\' && bytes[i + 3] == b'\'';
                    let is_simple_char =
                        i + 2 < len && bytes[i + 1] != b'\\' && bytes[i + 2] == b'\'';
                    if is_escaped_char {
                        for slot in &mut z[i..=(i + 3)] {
                            *slot = LexZone::StringLit;
                        }
                        i += 4;
                        continue;
                    } else if is_simple_char {
                        for slot in &mut z[i..=(i + 2)] {
                            *slot = LexZone::StringLit;
                        }
                        i += 3;
                        continue;
                    }
                } else {
                    z[i] = LexZone::StringLit;
                    in_str = Some(b'\'');
                    i += 1;
                    continue;
                }
            }

            i += 1;
        }

        uncommented.push(mask_line(line, &z, false));
        code_only.push(mask_line(line, &z, true));
        zones_all.push(z);
    }

    (zones_all, uncommented, code_only)
}

fn mask_line(line: &str, zones: &[LexZone], mask_strings: bool) -> String {
    let mut out = String::with_capacity(line.len());
    for (idx, ch) in line.char_indices() {
        let z = zones.get(idx).copied().unwrap_or(LexZone::Code);
        let hide = match z {
            LexZone::Code => false,
            LexZone::Comment => true,
            LexZone::StringLit => mask_strings,
        };
        if hide {
            for _ in 0..ch.len_utf8() {
                out.push(' ');
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn extract_ident_after(s: &str, kw: &str) -> Option<String> {
    let pos = s.find(kw)?;
    let rest = s[pos + kw.len()..].trim_start();
    // Skip Go receiver `(s *OrderService) `
    let rest = if kw.trim() == "func" && rest.starts_with('(') {
        if let Some(close) = rest.find(')') {
            rest[close + 1..].trim_start()
        } else {
            rest
        }
    } else {
        rest
    };
    let name: String = rest
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '.' || *c == ':')
        .collect();
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

fn classify_scope_header(uncommented: &str) -> Option<(String, String)> {
    let t = uncommented.trim();
    if t.is_empty() {
        return None;
    }
    for (kw, kind) in [
        ("defmodule ", "module"),
        ("module ", "module"),
        ("class ", "class"),
        ("interface ", "interface"),
        ("struct ", "struct"),
        ("impl ", "impl"),
        ("object ", "object"),
        ("func ", "function"),
        ("fun ", "function"),
        ("async fn ", "function"),
        ("fn ", "function"),
        ("async def ", "function"),
        ("def ", "function"),
        ("function ", "function"),
    ] {
        if let Some(name) = extract_ident_after(t, kw) {
            return Some((kind.to_string(), name));
        }
    }
    if t.contains("routing") || t.contains("routes.draw") || t.starts_with("scope ") {
        return Some(("routing".to_string(), "routing".to_string()));
    }
    None
}

fn collect_preceding_annotations(uncommented: &[String], line_idx: usize) -> Vec<String> {
    let mut anns = Vec::new();
    let mut j = line_idx;
    while j > 0 {
        j -= 1;
        let t = uncommented[j].trim();
        if t.starts_with('@') || t.starts_with("#[") {
            anns.push(t.to_string());
        } else if t.is_empty() {
            continue;
        } else {
            break;
        }
    }
    anns.reverse();
    anns
}

fn build_scopes(
    _raw_lines: &[String],
    uncommented: &[String],
    zones: &[Vec<LexZone>],
    lang: CodeLanguage,
) -> Vec<ScopeSpan> {
    let mut scopes = Vec::new();
    let n = uncommented.len();

    if lang == CodeLanguage::Python {
        let mut stack: Vec<(usize, ScopeSpan)> = Vec::new();
        for (i, line) in uncommented.iter().enumerate() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let indent = line.chars().take_while(|c| *c == ' ' || *c == '\t').count();
            while let Some((top_indent, _)) = stack.last() {
                if indent <= *top_indent {
                    let (_, mut sc) = stack.pop().unwrap();
                    sc.end_line = i.saturating_sub(1);
                    scopes.push(sc);
                } else {
                    break;
                }
            }
            if let Some((kind, name)) = classify_scope_header(trimmed) {
                let anns = collect_preceding_annotations(uncommented, i);
                stack.push((
                    indent,
                    ScopeSpan {
                        kind,
                        name,
                        start_line: i,
                        end_line: n.saturating_sub(1),
                        depth: stack.len(),
                        annotations: anns,
                    },
                ));
            }
        }
        while let Some((_, mut sc)) = stack.pop() {
            sc.end_line = n.saturating_sub(1);
            scopes.push(sc);
        }
        return scopes;
    }

    if matches!(lang, CodeLanguage::Ruby | CodeLanguage::Elixir) {
        let mut stack: Vec<ScopeSpan> = Vec::new();
        for (i, line) in uncommented.iter().enumerate() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some((kind, name)) = classify_scope_header(trimmed) {
                let anns = collect_preceding_annotations(uncommented, i);
                let is_single_line = trimmed.ends_with(" end") || trimmed.contains(", do:");
                let sc = ScopeSpan {
                    kind,
                    name,
                    start_line: i,
                    end_line: i,
                    depth: stack.len(),
                    annotations: anns,
                };
                if is_single_line {
                    scopes.push(sc);
                } else {
                    stack.push(sc);
                }
            } else if trimmed.ends_with(" do") || trimmed.contains(" do |") {
                stack.push(ScopeSpan {
                    kind: "block".to_string(),
                    name: trimmed
                        .split_whitespace()
                        .next()
                        .unwrap_or("do")
                        .to_string(),
                    start_line: i,
                    end_line: i,
                    depth: stack.len(),
                    annotations: Vec::new(),
                });
            } else if trimmed == "end" || trimmed.starts_with("end ") || trimmed.starts_with("end)")
            {
                if let Some(mut sc) = stack.pop() {
                    sc.end_line = i;
                    scopes.push(sc);
                }
            }
        }
        while let Some(mut sc) = stack.pop() {
            sc.end_line = n.saturating_sub(1);
            scopes.push(sc);
        }
        return scopes;
    }

    // Brace-delimited languages (Go, Kotlin, PHP, Rust, TypeScript)
    let mut brace_depth = 0usize;
    let mut stack: Vec<(usize, ScopeSpan)> = Vec::new();
    let mut pending_header: Option<(usize, String, String, Vec<String>)> = None;

    for (i, line) in uncommented.iter().enumerate() {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            if let Some((kind, name)) = classify_scope_header(trimmed) {
                let anns = collect_preceding_annotations(uncommented, i);
                pending_header = Some((i, kind, name, anns));
            }
        }

        let z = &zones[i];
        let bytes = line.as_bytes();
        for (bi, &b) in bytes.iter().enumerate() {
            if z.get(bi).copied().unwrap_or(LexZone::Code) != LexZone::Code {
                continue;
            }
            if b == b'{' {
                brace_depth += 1;
                if let Some((start_line, kind, name, annotations)) = pending_header.take() {
                    stack.push((
                        brace_depth,
                        ScopeSpan {
                            kind,
                            name,
                            start_line,
                            end_line: i,
                            depth: stack.len(),
                            annotations,
                        },
                    ));
                }
            } else if b == b'}' {
                while let Some((open_depth, _)) = stack.last() {
                    if *open_depth >= brace_depth {
                        let (_, mut sc) = stack.pop().unwrap();
                        sc.end_line = i;
                        scopes.push(sc);
                    } else {
                        break;
                    }
                }
                brace_depth = brace_depth.saturating_sub(1);
            }
        }
    }

    while let Some((_, mut sc)) = stack.pop() {
        sc.end_line = n.saturating_sub(1);
        scopes.push(sc);
    }

    scopes.sort_by_key(|s| (s.start_line, s.depth));
    scopes
}

// =============================================================================
// Stage 1: Wide Grep-Scope Sieve (Zero-Dep `grep-ast` Engine)
// =============================================================================

/// Matches a simple regex-like pattern supporting `|`, `.*`, and escaped chars (`\.`, `\(`, etc.).
/// Returns byte spans `(start, end)` in `line`.
fn find_pattern_spans(line: &str, pattern: &str, ignore_case: bool) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let hay = if ignore_case {
        line.to_lowercase()
    } else {
        line.to_string()
    };
    let branches = split_unescaped(pattern, '|');
    for raw_branch in branches {
        let b = raw_branch.trim();
        if b.is_empty() {
            continue;
        }
        let branch = if ignore_case {
            b.to_lowercase()
        } else {
            b.to_string()
        };
        let parts = split_wildcard(&branch);
        if parts.is_empty() {
            continue;
        }
        if parts.len() == 1 {
            let needle = unescape_regex(&parts[0]);
            if needle.is_empty() {
                continue;
            }
            let mut offset = 0usize;
            while let Some(pos) = hay[offset..].find(&needle) {
                let s = offset + pos;
                let e = s + needle.len();
                spans.push((s, e));
                offset = e.max(s + 1);
            }
        } else {
            // Sequential `part0 .* part1 .* ...` match
            let first = unescape_regex(&parts[0]);
            let mut search_from = 0usize;
            while let Some(pos) = hay[search_from..].find(&first) {
                let start = search_from + pos;
                let mut cursor = start + first.len();
                let mut ok = true;
                for p in &parts[1..] {
                    let needle = unescape_regex(p);
                    if needle.is_empty() {
                        continue;
                    }
                    if let Some(rel) = hay[cursor..].find(&needle) {
                        cursor += rel + needle.len();
                    } else {
                        ok = false;
                        break;
                    }
                }
                if ok {
                    spans.push((start, cursor));
                    search_from = cursor.max(start + 1);
                } else {
                    break;
                }
            }
        }
    }
    spans
}

fn split_unescaped(s: &str, sep: char) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut esc = false;
    for ch in s.chars() {
        if esc {
            cur.push('\\');
            cur.push(ch);
            esc = false;
        } else if ch == '\\' {
            esc = true;
        } else if ch == sep {
            parts.push(std::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
    }
    if esc {
        cur.push('\\');
    }
    parts.push(cur);
    parts
}

fn split_wildcard(s: &str) -> Vec<String> {
    // Splits on unescaped `.*`
    let mut out = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            cur.push('\\');
            cur.push(chars[i + 1]);
            i += 2;
        } else if chars[i] == '.' && i + 1 < chars.len() && chars[i + 1] == '*' {
            out.push(std::mem::take(&mut cur));
            i += 2;
        } else {
            cur.push(chars[i]);
            i += 1;
        }
    }
    out.push(cur);
    out
}

fn unescape_regex(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(next) = chars.next() {
                out.push(next);
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeGrepFileMatch {
    pub path: String,
    pub language: CodeLanguage,
    pub content_sha256: String,
    pub hit_lines: Vec<usize>,          // 1-based
    pub comment_only_lines: Vec<usize>, // 1-based hits that occurred ONLY inside comments/strings
    pub enclosing_scopes: Vec<String>,
    pub rendered_context: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeGrepScopeReport {
    pub pattern: String,
    pub ignore_case: bool,
    pub exclude_comments: bool,
    pub files_scanned: usize,
    pub files_matched: usize,
    pub total_hit_lines: usize,
    pub false_positive_comment_hits: usize,
    pub matches: Vec<CodeGrepFileMatch>,
}

/// Executes Stage 1 wide search (`grep-ast` equivalent) with `│`/`█`/`⋮` hierarchical context.
pub fn code_grep_scope(
    files: &[CodeFileInput],
    pattern: &str,
    ignore_case: bool,
    exclude_comments: bool,
) -> AbrialResult<CodeGrepScopeReport> {
    if pattern.trim().is_empty() {
        return Err(AbrialError::Schema(
            "Stage 1 code_grep_scope pattern cannot be empty".to_string(),
        ));
    }
    let mut matches = Vec::new();
    let mut total_hit_lines = 0usize;
    let mut false_positive_comment_hits = 0usize;

    for f in files {
        let idx = SourceFileIndex::build(&f.path, &f.content, f.language);
        let mut hit_set: BTreeSet<usize> = BTreeSet::new();
        let mut comment_only: Vec<usize> = Vec::new();

        for (li, raw_line) in idx.lines.iter().enumerate() {
            let spans = find_pattern_spans(raw_line, pattern, ignore_case);
            if spans.is_empty() {
                continue;
            }
            let all_non_code = spans.iter().all(|&(s, e)| idx.span_is_non_code(li, s, e));
            if all_non_code {
                false_positive_comment_hits += 1;
                comment_only.push(li + 1);
                if exclude_comments {
                    continue;
                }
            }
            hit_set.insert(li);
        }

        if !hit_set.is_empty() {
            total_hit_lines += hit_set.len();
            let mut scopes_seen: Vec<String> = Vec::new();
            for &li in &hit_set {
                let sp = idx.enclosing_scope_path(li);
                if !scopes_seen.contains(&sp) {
                    scopes_seen.push(sp);
                }
            }
            let rendered_context = idx.render_tree_context(&hit_set);
            matches.push(CodeGrepFileMatch {
                path: idx.path,
                language: idx.language,
                content_sha256: idx.content_sha256,
                hit_lines: hit_set.into_iter().map(|i| i + 1).collect(),
                comment_only_lines: comment_only,
                enclosing_scopes: scopes_seen,
                rendered_context,
            });
        }
    }

    Ok(CodeGrepScopeReport {
        pattern: pattern.to_string(),
        ignore_case,
        exclude_comments,
        files_scanned: files.len(),
        files_matched: matches.len(),
        total_hit_lines,
        false_positive_comment_hits,
        matches,
    })
}

// =============================================================================
// Stage 2: Structural Capture Filter (Zero-Dep `ast-grep` Engine)
// =============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructuralMatch {
    pub rule_id: String,
    pub category: String, // rest_endpoint | kafka_producer | kafka_consumer | custom_pattern
    pub language: CodeLanguage,
    pub file: String,
    pub line: usize, // 1-based
    pub enclosing_scope: String,
    pub anchor: String,
    pub snippet_sha256: String,
    pub captures: BTreeMap<String, String>,
    pub raw_line: String,
    pub context_preview: String,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructuralScanReport {
    pub files_scanned: usize,
    pub stage1_raw_candidates: usize,
    pub stage2_confirmed_matches: usize,
    pub rejected_false_positives: usize,
    pub false_positive_reduction_pct: u32,
    pub rag_fallback_recommended: bool,
    pub macro_or_dynamic_warnings: Vec<String>,
    pub matches: Vec<StructuralMatch>,
}

#[derive(Debug, Clone, Default)]
pub struct StructuralMatchOptions {
    /// Optional custom structural pattern with `$VAR` / `$$$` captures (e.g. `$ROUTER.GET($PATH, $HANDLER)`).
    pub custom_pattern: Option<String>,
    /// Optional scope constraint for custom pattern (`any`, `function`, `class`).
    pub inside_scope: Option<String>,
    /// Optional service name override (defaults to filename stem / module).
    pub service_name: Option<String>,
}

fn first_quoted_string(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'"' || b == b'\'' || b == b'`' {
            let q = b;
            let mut j = i + 1;
            let mut escaped = false;
            let mut out = String::new();
            while j < bytes.len() {
                let c = bytes[j];
                if escaped {
                    out.push(c as char);
                    escaped = false;
                } else if c == b'\\' && q != b'`' {
                    escaped = true;
                } else if c == q {
                    return Some(out);
                } else {
                    out.push(c as char);
                }
                j += 1;
            }
        }
    }
    None
}

fn split_call_args(arg_str: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    let mut in_q: Option<char> = None;
    let mut esc = false;

    for ch in arg_str.chars() {
        if let Some(q) = in_q {
            cur.push(ch);
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == q {
                in_q = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' | '`' => {
                in_q = Some(ch);
                cur.push(ch);
            }
            '(' | '[' | '{' => {
                depth += 1;
                cur.push(ch);
            }
            ')' | ']' | '}' => {
                depth -= 1;
                cur.push(ch);
            }
            ',' if depth == 0 => {
                args.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    if !cur.trim().is_empty() {
        args.push(cur.trim().to_string());
    }
    args
}

fn extract_paren_args(s: &str, open_paren_pos: usize) -> Option<Vec<String>> {
    let rest = &s[open_paren_pos + 1..];
    let mut depth = 1i32;
    let mut in_q: Option<char> = None;
    let mut esc = false;
    let mut end_idx = None;
    for (idx, ch) in rest.char_indices() {
        if let Some(q) = in_q {
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == q {
                in_q = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' | '`' => in_q = Some(ch),
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    end_idx = Some(idx);
                    break;
                }
            }
            _ => {}
        }
    }
    let slice = match end_idx {
        Some(e) => &rest[..e],
        None => rest,
    };
    Some(split_call_args(slice))
}

fn clean_literal(raw: &str) -> String {
    raw.trim()
        .trim_matches(|c| c == '"' || c == '\'' || c == '`' || c == ':')
        .to_string()
}

fn infer_service_name(path: &str, override_name: Option<&str>) -> String {
    if let Some(s) = override_name.map(str::trim).filter(|s| !s.is_empty()) {
        return s.to_string();
    }
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let stem = file.split('.').next().unwrap_or("Service");
    let cleaned: String = stem
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    if cleaned.is_empty() {
        "Service".to_string()
    } else {
        cleaned
    }
}

/// Custom structural pattern matcher with `$VAR` and `$$$` placeholders (evaluated on uncommented code).
fn match_custom_pattern(line: &str, pattern: &str) -> Option<BTreeMap<String, String>> {
    // Tokenize pattern into literal pieces and placeholders (`$NAME`, `$$$`)
    #[derive(Debug)]
    enum PatTok {
        Lit(String),
        Var(String),
        Multi,
    }
    let mut toks = Vec::new();
    let chars: Vec<char> = pattern.trim().chars().collect();
    let mut i = 0usize;
    let mut lit = String::new();
    while i < chars.len() {
        if chars[i] == '$' && i + 2 < chars.len() && chars[i + 1] == '$' && chars[i + 2] == '$' {
            if !lit.is_empty() {
                toks.push(PatTok::Lit(std::mem::take(&mut lit)));
            }
            toks.push(PatTok::Multi);
            i += 3;
        } else if chars[i] == '$'
            && i + 1 < chars.len()
            && (chars[i + 1].is_ascii_alphabetic() || chars[i + 1] == '_')
        {
            if !lit.is_empty() {
                toks.push(PatTok::Lit(std::mem::take(&mut lit)));
            }
            i += 1;
            let mut v = String::new();
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                v.push(chars[i]);
                i += 1;
            }
            toks.push(PatTok::Var(v));
        } else {
            lit.push(chars[i]);
            i += 1;
        }
    }
    if !lit.is_empty() {
        toks.push(PatTok::Lit(lit));
    }
    if toks.is_empty() {
        return None;
    }

    // Find anchor on first literal token (if present)
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }

    let mut pos = 0usize;
    let mut captures = BTreeMap::new();
    for ti in 0..toks.len() {
        match &toks[ti] {
            PatTok::Lit(l) => {
                let l_trim = l.trim();
                if l_trim.is_empty() {
                    continue;
                }
                let found = trimmed[pos..].find(l_trim)?;
                pos += found + l_trim.len();
            }
            PatTok::Multi => {
                if let Some(PatTok::Lit(next_l)) = toks.get(ti + 1) {
                    let nl = next_l.trim();
                    if !nl.is_empty() {
                        let found = trimmed[pos..].find(nl)?;
                        pos += found;
                    }
                } else {
                    pos = trimmed.len();
                }
            }
            PatTok::Var(name) => {
                let slice = trimmed[pos..].trim_start();
                let leading_ws = trimmed[pos..].len() - slice.len();
                pos += leading_ws;
                if let Some(PatTok::Lit(next_l)) = toks.get(ti + 1) {
                    let nl = next_l.trim();
                    if !nl.is_empty() {
                        let found = trimmed[pos..].find(nl)?;
                        let raw_cap = trimmed[pos..pos + found].trim();
                        if raw_cap.is_empty() {
                            return None;
                        }
                        // For `$ROUTER` right before `.`, take the trailing identifier segment
                        let final_cap = if nl.starts_with('.') {
                            raw_cap
                                .rsplit(|c: char| !c.is_alphanumeric() && c != '_' && c != ':')
                                .next()
                                .unwrap_or(raw_cap)
                        } else {
                            raw_cap
                        };
                        if final_cap.is_empty() {
                            return None;
                        }
                        captures.insert(name.clone(), clean_literal(final_cap));
                        pos += found;
                        continue;
                    }
                }
                // Trailing variable: grab until comma/paren/eol
                let raw_cap: String = trimmed[pos..]
                    .chars()
                    .take_while(|c| !matches!(c, ',' | ')' | ';' | '{'))
                    .collect();
                let cleaned = clean_literal(&raw_cap);
                if cleaned.is_empty() {
                    return None;
                }
                captures.insert(name.clone(), cleaned);
                pos += raw_cap.len();
            }
        }
    }
    Some(captures)
}

/// Checks if a raw line looks like a Stage 1 REST/Kafka candidate (broad text heuristic, including comments!).
fn is_stage1_raw_candidate(raw_line: &str) -> bool {
    const HINTS: &[&str] = &[
        "@GetMapping",
        "@PostMapping",
        "@PutMapping",
        "@DeleteMapping",
        "@RequestMapping",
        "@RestController",
        "@KafkaListener",
        "KafkaTemplate",
        ".GET(",
        ".POST(",
        ".PUT(",
        ".DELETE(",
        "HandleFunc(",
        ".Handle(",
        "Route::",
        "#[Route",
        "#[get(",
        "#[post(",
        "resources :",
        "KafkaProducer::send",
        "KafkaEx.produce",
        "KafkaConsumer",
        "SendMessage(",
        ".Subscribe(",
        ".subscribe(",
        ".produce(",
        ".send(",
        "app.get(",
        "app.post(",
        "router.get(",
        "router.post(",
        "(\"GET\",",
        "(\"POST\",",
        "get \"",
        "post \"",
    ];
    HINTS.iter().any(|h| raw_line.contains(h))
}

fn make_structural_match(
    idx: &SourceFileIndex,
    line_0: usize,
    rule_id: &str,
    category: &str,
    captures: BTreeMap<String, String>,
    warnings: Vec<String>,
) -> StructuralMatch {
    let scope = idx.enclosing_scope_path(line_0);
    let anchor = format!("{}#L{}", scope, line_0 + 1);
    let raw_line = idx.lines[line_0].clone();
    let mut hit_set = BTreeSet::new();
    hit_set.insert(line_0);
    let context_preview = idx.render_tree_context(&hit_set);
    let snippet_sha256 = sha256_hex(format!("{scope}|{raw_line}").as_bytes())[..16].to_string();
    StructuralMatch {
        rule_id: rule_id.to_string(),
        category: category.to_string(),
        language: idx.language,
        file: idx.path.clone(),
        line: line_0 + 1,
        enclosing_scope: scope,
        anchor,
        snippet_sha256,
        captures,
        raw_line,
        context_preview,
        warnings,
    }
}

/// Executes Stage 2 comment/string-filtered structural pattern matching with `$VAR` captures.
pub fn code_structural_match(
    files: &[CodeFileInput],
    opts: &StructuralMatchOptions,
) -> AbrialResult<StructuralScanReport> {
    let mut matches = Vec::new();
    let mut stage1_raw_candidates = 0usize;
    let mut macro_or_dynamic_warnings = Vec::new();

    for f in files {
        let idx = SourceFileIndex::build(&f.path, &f.content, f.language);
        let svc = infer_service_name(&idx.path, opts.service_name.as_deref());

        // Custom structural DSL mode
        if let Some(ref custom_pat) = opts.custom_pattern {
            if !custom_pat.trim().is_empty() {
                let scope_req = opts.inside_scope.as_deref().unwrap_or("any");
                for (li, raw_line) in idx.lines.iter().enumerate() {
                    let raw_hit = match_custom_pattern(raw_line, custom_pat).is_some();
                    if raw_hit {
                        stage1_raw_candidates += 1;
                    }
                    let uncomm = &idx.uncommented_lines[li];
                    if uncomm.trim().is_empty() {
                        continue;
                    }
                    if !idx.is_inside_scope_kind(li, scope_req) {
                        continue;
                    }
                    if let Some(mut caps) = match_custom_pattern(uncomm, custom_pat) {
                        caps.entry("SERVICE".to_string())
                            .or_insert_with(|| svc.clone());
                        if let Some(fn_name) = idx.enclosing_function(li) {
                            caps.entry("ENCLOSING_FN".to_string()).or_insert(fn_name);
                        }
                        if let Some(cls_name) = idx.enclosing_class_or_module(li) {
                            caps.entry("ENCLOSING_CLASS".to_string())
                                .or_insert(cls_name);
                        }
                        matches.push(make_structural_match(
                            &idx,
                            li,
                            "custom-structural-pattern",
                            "custom_pattern",
                            caps,
                            Vec::new(),
                        ));
                    }
                }
                continue;
            }
        }

        // Built-in multi-language REST API & Kafka Reverse-Engineering rule catalog
        for (li, raw_line) in idx.lines.iter().enumerate() {
            if is_stage1_raw_candidate(raw_line) {
                stage1_raw_candidates += 1;
            }
            let uncomm = idx.uncommented_lines[li].trim();
            let code_only = idx.code_only_lines[li].trim();
            if uncomm.is_empty() {
                continue;
            }

            // Detect Go / generic dynamic route registration in loops (§8.2 Problem 3)
            if code_only.contains(".Handle(") && !uncomm.contains('"') && !uncomm.contains('\'') {
                let w = format!(
                    "{}:{}: DYNAMIC_ROUTE_LOOP — dynamic route registration detected (`{}`); static scan cannot expand runtime config routes.",
                    idx.path,
                    li + 1,
                    uncomm
                );
                if !macro_or_dynamic_warnings.contains(&w) {
                    macro_or_dynamic_warnings.push(w);
                }
            }

            match idx.language {
                CodeLanguage::Go => {
                    // Gin / Echo: router.GET("/orders", HandleOrders)
                    for method in ["GET", "POST", "PUT", "DELETE", "PATCH"] {
                        let needle = format!(".{method}(");
                        if let Some(pos) = code_only.find(&needle) {
                            if let Some(upos) = uncomm.find(&needle) {
                                let paren = upos + needle.len() - 1;
                                if let Some(args) = extract_paren_args(uncomm, paren) {
                                    if args.len() >= 2 {
                                        let mut caps = BTreeMap::new();
                                        caps.insert("SERVICE".into(), svc.clone());
                                        caps.insert("METHOD".into(), method.into());
                                        caps.insert("PATH".into(), clean_literal(&args[0]));
                                        caps.insert("HANDLER".into(), clean_literal(&args[1]));
                                        let _ = pos;
                                        matches.push(make_structural_match(
                                            &idx,
                                            li,
                                            "go-http-route",
                                            "rest_endpoint",
                                            caps,
                                            Vec::new(),
                                        ));
                                    }
                                }
                            }
                        }
                    }
                    // net/http: http.HandleFunc("/orders", handleOrders)
                    if code_only.contains("HandleFunc(") {
                        if let Some(upos) = uncomm.find("HandleFunc(") {
                            if let Some(args) =
                                extract_paren_args(uncomm, upos + "HandleFunc".len())
                            {
                                if args.len() >= 2 {
                                    let mut caps = BTreeMap::new();
                                    caps.insert("SERVICE".into(), svc.clone());
                                    caps.insert("METHOD".into(), "ANY".into());
                                    caps.insert("PATH".into(), clean_literal(&args[0]));
                                    caps.insert("HANDLER".into(), clean_literal(&args[1]));
                                    matches.push(make_structural_match(
                                        &idx,
                                        li,
                                        "go-net-http-handlefunc",
                                        "rest_endpoint",
                                        caps,
                                        Vec::new(),
                                    ));
                                }
                            }
                        }
                    }
                    // Kafka Sarama producer / consumer
                    if code_only.contains("SendMessage(") {
                        let topic =
                            first_quoted_string(uncomm).unwrap_or_else(|| "unknown_topic".into());
                        let mut caps = BTreeMap::new();
                        caps.insert("SERVICE".into(), svc.clone());
                        caps.insert("TOPIC".into(), topic);
                        caps.insert(
                            "HANDLER".into(),
                            idx.enclosing_function(li)
                                .unwrap_or_else(|| "SendMessage".into()),
                        );
                        matches.push(make_structural_match(
                            &idx,
                            li,
                            "go-kafka-produce",
                            "kafka_producer",
                            caps,
                            Vec::new(),
                        ));
                    }
                    if code_only.contains("Subscribe(") {
                        if let Some(topic) = first_quoted_string(uncomm) {
                            let mut caps = BTreeMap::new();
                            caps.insert("SERVICE".into(), svc.clone());
                            caps.insert("TOPIC".into(), topic);
                            caps.insert(
                                "HANDLER".into(),
                                idx.enclosing_function(li)
                                    .unwrap_or_else(|| "Subscribe".into()),
                            );
                            matches.push(make_structural_match(
                                &idx,
                                li,
                                "go-kafka-consume",
                                "kafka_consumer",
                                caps,
                                Vec::new(),
                            ));
                        }
                    }
                }

                CodeLanguage::Kotlin => {
                    // Spring annotations: @GetMapping("/orders"), @PostMapping, @PutMapping, @DeleteMapping, @RequestMapping
                    for (ann, method) in [
                        ("@GetMapping", "GET"),
                        ("@PostMapping", "POST"),
                        ("@PutMapping", "PUT"),
                        ("@DeleteMapping", "DELETE"),
                        ("@PatchMapping", "PATCH"),
                    ] {
                        if code_only.contains(ann) {
                            let path_val =
                                first_quoted_string(uncomm).unwrap_or_else(|| "/".into());
                            let handler = next_decl_name(&idx.uncommented_lines, li, "fun ")
                                .or_else(|| idx.enclosing_function(li))
                                .unwrap_or_else(|| "handler".into());
                            let ctrl = idx
                                .enclosing_class_or_module(li)
                                .unwrap_or_else(|| svc.clone());
                            let mut caps = BTreeMap::new();
                            caps.insert("SERVICE".into(), svc.clone());
                            caps.insert("CONTROLLER".into(), ctrl);
                            caps.insert("METHOD".into(), method.into());
                            caps.insert("PATH".into(), path_val);
                            caps.insert("HANDLER".into(), handler);
                            matches.push(make_structural_match(
                                &idx,
                                li,
                                "kotlin-spring-endpoint",
                                "rest_endpoint",
                                caps,
                                Vec::new(),
                            ));
                        }
                    }
                    // Ktor routing: get("/orders") { ... }
                    if idx.enclosing_scopes(li).iter().any(|s| s.kind == "routing") {
                        for (kw, method) in [
                            ("get(", "GET"),
                            ("post(", "POST"),
                            ("put(", "PUT"),
                            ("delete(", "DELETE"),
                        ] {
                            if code_only.starts_with(kw) {
                                if let Some(path_val) = first_quoted_string(uncomm) {
                                    let mut caps = BTreeMap::new();
                                    caps.insert("SERVICE".into(), svc.clone());
                                    caps.insert("METHOD".into(), method.into());
                                    caps.insert("PATH".into(), path_val);
                                    caps.insert("HANDLER".into(), "ktor_route".into());
                                    matches.push(make_structural_match(
                                        &idx,
                                        li,
                                        "kotlin-ktor-route",
                                        "rest_endpoint",
                                        caps,
                                        Vec::new(),
                                    ));
                                }
                            }
                        }
                    }
                    // KafkaTemplate.send("topic", payload) strictly inside function!
                    if code_only.contains(".send(")
                        && (code_only.to_ascii_lowercase().contains("kafka")
                            || idx.is_inside_scope_kind(li, "function"))
                    {
                        if let Some(upos) = uncomm.find(".send(") {
                            if let Some(args) = extract_paren_args(uncomm, upos + ".send".len()) {
                                if !args.is_empty() {
                                    let topic = clean_literal(&args[0]);
                                    if !topic.is_empty() {
                                        let mut caps = BTreeMap::new();
                                        caps.insert("SERVICE".into(), svc.clone());
                                        caps.insert("TOPIC".into(), topic);
                                        caps.insert(
                                            "HANDLER".into(),
                                            idx.enclosing_function(li)
                                                .unwrap_or_else(|| "send".into()),
                                        );
                                        if let Some(c) = idx.enclosing_class_or_module(li) {
                                            caps.insert("CONTROLLER".into(), c);
                                        }
                                        matches.push(make_structural_match(
                                            &idx,
                                            li,
                                            "kotlin-kafka-send",
                                            "kafka_producer",
                                            caps,
                                            Vec::new(),
                                        ));
                                    }
                                }
                            }
                        }
                    }
                    // @KafkaListener(topics = ["orders.created"])
                    if code_only.contains("@KafkaListener") {
                        if let Some(topic) = first_quoted_string(uncomm) {
                            let handler = next_decl_name(&idx.uncommented_lines, li, "fun ")
                                .unwrap_or_else(|| "onMessage".into());
                            let mut caps = BTreeMap::new();
                            caps.insert("SERVICE".into(), svc.clone());
                            caps.insert("TOPIC".into(), topic);
                            caps.insert("HANDLER".into(), handler);
                            matches.push(make_structural_match(
                                &idx,
                                li,
                                "kotlin-kafka-listener",
                                "kafka_consumer",
                                caps,
                                Vec::new(),
                            ));
                        }
                    }
                }

                CodeLanguage::Php => {
                    for (kw, method) in [
                        ("Route::get(", "GET"),
                        ("Route::post(", "POST"),
                        ("Route::put(", "PUT"),
                        ("Route::delete(", "DELETE"),
                        ("Route::apiResource(", "RESOURCE"),
                    ] {
                        if code_only.contains(kw) {
                            if let Some(upos) = uncomm.find(kw) {
                                let paren = upos + kw.len() - 1;
                                if let Some(args) = extract_paren_args(uncomm, paren) {
                                    if args.len() >= 2 {
                                        let mut caps = BTreeMap::new();
                                        caps.insert("SERVICE".into(), svc.clone());
                                        caps.insert("METHOD".into(), method.into());
                                        caps.insert("PATH".into(), clean_literal(&args[0]));
                                        caps.insert("HANDLER".into(), clean_literal(&args[1]));
                                        matches.push(make_structural_match(
                                            &idx,
                                            li,
                                            "php-laravel-route",
                                            "rest_endpoint",
                                            caps,
                                            Vec::new(),
                                        ));
                                    }
                                }
                            }
                        }
                    }
                    if code_only.contains("#[Route(") {
                        if let Some(path_val) = first_quoted_string(uncomm) {
                            let handler = next_decl_name(&idx.uncommented_lines, li, "function ")
                                .unwrap_or_else(|| "action".into());
                            let mut caps = BTreeMap::new();
                            caps.insert("SERVICE".into(), svc.clone());
                            caps.insert("METHOD".into(), "ANY".into());
                            caps.insert("PATH".into(), path_val);
                            caps.insert("HANDLER".into(), handler);
                            matches.push(make_structural_match(
                                &idx,
                                li,
                                "php-symfony-route",
                                "rest_endpoint",
                                caps,
                                Vec::new(),
                            ));
                        }
                    }
                    if code_only.contains("KafkaProducer::send(") {
                        if let Some(topic) = first_quoted_string(uncomm) {
                            let mut caps = BTreeMap::new();
                            caps.insert("SERVICE".into(), svc.clone());
                            caps.insert("TOPIC".into(), topic);
                            caps.insert(
                                "HANDLER".into(),
                                idx.enclosing_function(li).unwrap_or_else(|| "send".into()),
                            );
                            matches.push(make_structural_match(
                                &idx,
                                li,
                                "php-kafka-produce",
                                "kafka_producer",
                                caps,
                                Vec::new(),
                            ));
                        }
                    }
                }

                CodeLanguage::Ruby => {
                    if code_only.starts_with("resources :") {
                        let res = uncomm
                            .strip_prefix("resources :")
                            .unwrap_or("")
                            .split(|c: char| !c.is_alphanumeric() && c != '_')
                            .next()
                            .unwrap_or("resource");
                        let w = format!(
                            "{}:{}: METAPROGRAMMING_EXPANSION — Rails `resources :{res}` dynamically generates 7 CRUD routes (index/show/new/create/edit/update/destroy).",
                            idx.path,
                            li + 1
                        );
                        macro_or_dynamic_warnings.push(w.clone());
                        let mut caps = BTreeMap::new();
                        caps.insert("SERVICE".into(), svc.clone());
                        caps.insert("METHOD".into(), "CRUD_7".into());
                        caps.insert("PATH".into(), format!("/{res}"));
                        caps.insert("HANDLER".into(), format!("{res}_controller"));
                        matches.push(make_structural_match(
                            &idx,
                            li,
                            "ruby-rails-resources",
                            "rest_endpoint",
                            caps,
                            vec![w],
                        ));
                    } else {
                        for (kw, method) in [
                            ("get ", "GET"),
                            ("post ", "POST"),
                            ("put ", "PUT"),
                            ("delete ", "DELETE"),
                        ] {
                            if code_only.starts_with(kw) {
                                if let Some(path_val) = first_quoted_string(uncomm) {
                                    let handler = uncomm
                                        .split("to:")
                                        .nth(1)
                                        .and_then(first_quoted_string)
                                        .unwrap_or_else(|| "rails_action".into());
                                    let mut caps = BTreeMap::new();
                                    caps.insert("SERVICE".into(), svc.clone());
                                    caps.insert("METHOD".into(), method.into());
                                    caps.insert("PATH".into(), path_val);
                                    caps.insert("HANDLER".into(), handler);
                                    matches.push(make_structural_match(
                                        &idx,
                                        li,
                                        "ruby-rails-route",
                                        "rest_endpoint",
                                        caps,
                                        Vec::new(),
                                    ));
                                }
                            }
                        }
                    }
                    if code_only.contains(".produce(") && uncomm.contains("topic:") {
                        if let Some(topic) =
                            uncomm.split("topic:").nth(1).and_then(first_quoted_string)
                        {
                            let mut caps = BTreeMap::new();
                            caps.insert("SERVICE".into(), svc.clone());
                            caps.insert("TOPIC".into(), topic);
                            caps.insert(
                                "HANDLER".into(),
                                idx.enclosing_function(li)
                                    .unwrap_or_else(|| "produce".into()),
                            );
                            matches.push(make_structural_match(
                                &idx,
                                li,
                                "ruby-kafka-produce",
                                "kafka_producer",
                                caps,
                                Vec::new(),
                            ));
                        }
                    }
                    if code_only.contains(".subscribe(") {
                        if let Some(topic) = first_quoted_string(uncomm) {
                            let mut caps = BTreeMap::new();
                            caps.insert("SERVICE".into(), svc.clone());
                            caps.insert("TOPIC".into(), topic);
                            caps.insert(
                                "HANDLER".into(),
                                idx.enclosing_function(li)
                                    .unwrap_or_else(|| "subscribe".into()),
                            );
                            matches.push(make_structural_match(
                                &idx,
                                li,
                                "ruby-kafka-consume",
                                "kafka_consumer",
                                caps,
                                Vec::new(),
                            ));
                        }
                    }
                }

                CodeLanguage::Elixir => {
                    for (kw, method) in [
                        ("get ", "GET"),
                        ("post ", "POST"),
                        ("put ", "PUT"),
                        ("delete ", "DELETE"),
                    ] {
                        if code_only.starts_with(kw) && uncomm.contains(',') {
                            let rest = uncomm.strip_prefix(kw).unwrap_or("");
                            let args = split_call_args(rest);
                            if args.len() >= 2 {
                                let mut caps = BTreeMap::new();
                                caps.insert("SERVICE".into(), svc.clone());
                                caps.insert("METHOD".into(), method.into());
                                caps.insert("PATH".into(), clean_literal(&args[0]));
                                let handler = if args.len() >= 3 {
                                    format!(
                                        "{}.{}",
                                        clean_literal(&args[1]),
                                        clean_literal(&args[2])
                                    )
                                } else {
                                    clean_literal(&args[1])
                                };
                                caps.insert("HANDLER".into(), handler);
                                matches.push(make_structural_match(
                                    &idx,
                                    li,
                                    "elixir-phoenix-route",
                                    "rest_endpoint",
                                    caps,
                                    Vec::new(),
                                ));
                            }
                        }
                    }
                    if code_only.contains("KafkaEx.produce(") {
                        if let Some(topic) = first_quoted_string(uncomm) {
                            let mut caps = BTreeMap::new();
                            caps.insert("SERVICE".into(), svc.clone());
                            caps.insert("TOPIC".into(), topic);
                            caps.insert(
                                "HANDLER".into(),
                                idx.enclosing_function(li)
                                    .unwrap_or_else(|| "produce".into()),
                            );
                            matches.push(make_structural_match(
                                &idx,
                                li,
                                "elixir-kafka-produce",
                                "kafka_producer",
                                caps,
                                Vec::new(),
                            ));
                        }
                    }
                    if code_only.starts_with("use ") && uncomm.contains("KafkaConsumer") {
                        let topic = uncomm
                            .split("topic:")
                            .nth(1)
                            .and_then(first_quoted_string)
                            .unwrap_or_else(|| "macro_topic".into());
                        let w = format!(
                            "{}:{}: MACRO_METAPROGRAMMING_WARNING — Elixir compile-time macro `{}` generates consumer bindings dynamically.",
                            idx.path,
                            li + 1,
                            uncomm
                        );
                        macro_or_dynamic_warnings.push(w.clone());
                        let mut caps = BTreeMap::new();
                        caps.insert("SERVICE".into(), svc.clone());
                        caps.insert("TOPIC".into(), topic);
                        caps.insert(
                            "HANDLER".into(),
                            idx.enclosing_class_or_module(li)
                                .unwrap_or_else(|| "GenConsumer".into()),
                        );
                        matches.push(make_structural_match(
                            &idx,
                            li,
                            "elixir-kafka-macro",
                            "kafka_consumer",
                            caps,
                            vec![w],
                        ));
                    }
                }

                CodeLanguage::Rust => {
                    // Abrial router arm style: ("GET", ["kb", id, "storage", "status"]) => handler
                    for method in ["GET", "POST", "PUT", "DELETE", "PATCH"] {
                        let pat = format!("(\"{method}\", [");
                        if uncomm.contains(&pat) {
                            let segs = uncomm
                                .split(&pat)
                                .nth(1)
                                .and_then(|s| s.split(']').next())
                                .unwrap_or("");
                            let route_path = format!(
                                "/api/v1/{}",
                                segs.split(',')
                                    .map(|p| {
                                        let t = p.trim();
                                        if t.starts_with('"') {
                                            t.trim_matches('"').to_string()
                                        } else {
                                            format!("{{{t}}}")
                                        }
                                    })
                                    .filter(|p| !p.is_empty())
                                    .collect::<Vec<_>>()
                                    .join("/")
                            );
                            let handler = uncomm
                                .split("=>")
                                .nth(1)
                                .map(|s| s.trim().trim_end_matches([',', '{']).to_string())
                                .filter(|s| !s.is_empty())
                                .unwrap_or_else(|| "rust_handler".into());
                            let mut caps = BTreeMap::new();
                            caps.insert("SERVICE".into(), svc.clone());
                            caps.insert("METHOD".into(), method.into());
                            caps.insert("PATH".into(), route_path);
                            caps.insert("HANDLER".into(), handler);
                            matches.push(make_structural_match(
                                &idx,
                                li,
                                "rust-router-arm",
                                "rest_endpoint",
                                caps,
                                Vec::new(),
                            ));
                        }
                    }
                    // Actix / Rocket attribute: #[get("/items")]
                    for (attr, method) in [
                        ("#[get(", "GET"),
                        ("#[post(", "POST"),
                        ("#[put(", "PUT"),
                        ("#[delete(", "DELETE"),
                    ] {
                        if code_only.contains(attr) {
                            if let Some(p) = first_quoted_string(uncomm) {
                                let handler = next_decl_name(&idx.uncommented_lines, li, "fn ")
                                    .unwrap_or_else(|| "handler".into());
                                let mut caps = BTreeMap::new();
                                caps.insert("SERVICE".into(), svc.clone());
                                caps.insert("METHOD".into(), method.into());
                                caps.insert("PATH".into(), p);
                                caps.insert("HANDLER".into(), handler);
                                matches.push(make_structural_match(
                                    &idx,
                                    li,
                                    "rust-http-attr",
                                    "rest_endpoint",
                                    caps,
                                    Vec::new(),
                                ));
                            }
                        }
                    }
                }

                CodeLanguage::TypeScript => {
                    for (kw, method) in [
                        (".get(", "GET"),
                        (".post(", "POST"),
                        (".put(", "PUT"),
                        (".delete(", "DELETE"),
                    ] {
                        if code_only.contains(kw) {
                            if let Some(upos) = uncomm.find(kw) {
                                if let Some(args) = extract_paren_args(uncomm, upos + kw.len() - 1)
                                {
                                    if args.len() >= 2
                                        && (args[0].starts_with('"')
                                            || args[0].starts_with('\'')
                                            || args[0].starts_with('`'))
                                    {
                                        let mut caps = BTreeMap::new();
                                        caps.insert("SERVICE".into(), svc.clone());
                                        caps.insert("METHOD".into(), method.into());
                                        caps.insert("PATH".into(), clean_literal(&args[0]));
                                        caps.insert("HANDLER".into(), clean_literal(&args[1]));
                                        matches.push(make_structural_match(
                                            &idx,
                                            li,
                                            "ts-http-route",
                                            "rest_endpoint",
                                            caps,
                                            Vec::new(),
                                        ));
                                    }
                                }
                            }
                        }
                    }
                    if code_only.contains(".send(") && uncomm.contains("topic:") {
                        if let Some(topic) =
                            uncomm.split("topic:").nth(1).and_then(first_quoted_string)
                        {
                            let mut caps = BTreeMap::new();
                            caps.insert("SERVICE".into(), svc.clone());
                            caps.insert("TOPIC".into(), topic);
                            caps.insert(
                                "HANDLER".into(),
                                idx.enclosing_function(li).unwrap_or_else(|| "send".into()),
                            );
                            matches.push(make_structural_match(
                                &idx,
                                li,
                                "ts-kafka-produce",
                                "kafka_producer",
                                caps,
                                Vec::new(),
                            ));
                        }
                    }
                    if code_only.contains(".subscribe(") && uncomm.contains("topic:") {
                        if let Some(topic) =
                            uncomm.split("topic:").nth(1).and_then(first_quoted_string)
                        {
                            let mut caps = BTreeMap::new();
                            caps.insert("SERVICE".into(), svc.clone());
                            caps.insert("TOPIC".into(), topic);
                            caps.insert(
                                "HANDLER".into(),
                                idx.enclosing_function(li)
                                    .unwrap_or_else(|| "subscribe".into()),
                            );
                            matches.push(make_structural_match(
                                &idx,
                                li,
                                "ts-kafka-consume",
                                "kafka_consumer",
                                caps,
                                Vec::new(),
                            ));
                        }
                    }
                }

                CodeLanguage::Python => {
                    for (kw, method) in [
                        (".get(", "GET"),
                        (".post(", "POST"),
                        (".put(", "PUT"),
                        (".delete(", "DELETE"),
                        (".route(", "ANY"),
                    ] {
                        if code_only.starts_with('@') && code_only.contains(kw) {
                            if let Some(p) = first_quoted_string(uncomm) {
                                let handler = next_decl_name(&idx.uncommented_lines, li, "def ")
                                    .unwrap_or_else(|| "handler".into());
                                let mut caps = BTreeMap::new();
                                caps.insert("SERVICE".into(), svc.clone());
                                caps.insert("METHOD".into(), method.into());
                                caps.insert("PATH".into(), p);
                                caps.insert("HANDLER".into(), handler);
                                matches.push(make_structural_match(
                                    &idx,
                                    li,
                                    "py-http-route",
                                    "rest_endpoint",
                                    caps,
                                    Vec::new(),
                                ));
                            }
                        }
                    }
                }

                CodeLanguage::Auto => {}
            }
        }
    }

    let confirmed = matches.len();
    let raw_effective = stage1_raw_candidates.max(confirmed);
    let rejected = raw_effective.saturating_sub(confirmed);
    let reduction_pct = if raw_effective > 0 {
        ((rejected as f64 / raw_effective as f64) * 100.0).round() as u32
    } else {
        0
    };

    Ok(StructuralScanReport {
        files_scanned: files.len(),
        stage1_raw_candidates: raw_effective,
        stage2_confirmed_matches: confirmed,
        rejected_false_positives: rejected,
        false_positive_reduction_pct: reduction_pct,
        rag_fallback_recommended: confirmed == 0,
        macro_or_dynamic_warnings,
        matches,
    })
}

fn next_decl_name(uncommented: &[String], line_0: usize, kw: &str) -> Option<String> {
    for line in uncommented.iter().skip(line_0 + 1).take(4) {
        let t = line.trim();
        if t.is_empty() || t.starts_with('@') || t.starts_with("#[") {
            continue;
        }
        if let Some(name) = extract_ident_after(t, kw) {
            return Some(name);
        }
        break;
    }
    None
}

// =============================================================================
// Stage 3: Code-to-KB Materialization (`Network::ingest_code_scan`)
// =============================================================================

#[derive(Debug, Clone)]
pub struct CodeScanIngestRequest {
    pub files: Vec<CodeFileInput>,
    pub service_name: Option<String>,
    pub version: String,
    pub mode: IngestMode,
    pub actor_id: String,
    pub check_anchor_impact: bool,
    pub custom_pattern: Option<String>,
    pub inside_scope: Option<String>,
    pub timestamp: u64,
}

impl Default for CodeScanIngestRequest {
    fn default() -> Self {
        Self {
            files: Vec::new(),
            service_name: None,
            version: "v1".to_string(),
            mode: IngestMode::DraftL2,
            actor_id: "code_scanner".to_string(),
            check_anchor_impact: true,
            custom_pattern: None,
            inside_scope: None,
            timestamp: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeScanIngestReport {
    pub version: String,
    pub mode: IngestMode,
    pub scan: StructuralScanReport,
    pub planted_l2_cell_ids: Vec<String>,
    pub asserted_facts_count: usize,
    pub changed_anchors: Vec<ChangedAnchorInfo>,
    pub warnings: Vec<String>,
}

fn sanitize_code_ident(raw: &str, prefix: &str) -> String {
    let mut out = String::new();
    let mut prev_u = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_u = false;
        } else if !prev_u && !out.is_empty() {
            out.push('_');
            prev_u = true;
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

fn esc_ddl(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\r', " ")
        .replace('\n', " ")
}

const CODE_SCAN_SCHEMA_DDL: &str = r#"
CodeService:CLASS()
CodeEndpoint:CLASS()
CodeKafkaTopic:CLASS()
CodeExposesApi:LINK(Svc:{&CodeService}, Ep:{&CodeEndpoint}, Method:[STR], Path:[STR], Handler:[STR], Version:[STR], Status:[STR])
CodeProducesTopic:LINK(Svc:{&CodeService}, Topic:{&CodeKafkaTopic}, Handler:[STR], Version:[STR], Status:[STR])
CodeConsumesTopic:LINK(Svc:{&CodeService}, Topic:{&CodeKafkaTopic}, Handler:[STR], Version:[STR], Status:[STR])
CodeSourceAnchor:LINK(Svc:{&CodeService}, Target:[STR], File:[STR], Anchor:[STR], Version:[STR], Hash:[STR])
CodeEventFlow:LINK(Producer(P):{&CodeService}, Topic(T):{&CodeKafkaTopic}, Consumer(C):{&CodeService})
CodeEventFlow(P, T, C) :- CodeProducesTopic(P, T, H1, V1, S1), CodeConsumesTopic(C, T, H2, V2, S2).
"#;

impl Network {
    fn ensure_code_scan_schema(&mut self) -> AbrialResult<()> {
        if self.class_id("CodeService").is_none() {
            load_ddl(self, CODE_SCAN_SCHEMA_DDL, false)?;
        }
        Ok(())
    }

    fn collect_existing_code_anchors(&self) -> BTreeMap<(String, String), String> {
        let mut map = BTreeMap::new();
        let Some(lid) = self.link_id("CodeSourceAnchor") else {
            return map;
        };
        for f in self.facts() {
            if f.link_id != lid || f.args.len() < 6 {
                continue;
            }
            let file_s = self.display_object(f.args[2]).trim_matches('"').to_string();
            let anc_s = self.display_object(f.args[3]).trim_matches('"').to_string();
            let hash_s = self.display_object(f.args[5]).trim_matches('"').to_string();
            map.insert((file_s, anc_s), hash_s);
        }
        map
    }

    /// Runs Stage 2 structural extraction across `req.files`, checks `CodeSourceAnchor` drift,
    /// and materializes facts strictly under epistemic boundaries (`DraftL2` Machine Drafts OR
    /// `AssertDirect` with `status="extracted_code"`).
    pub fn ingest_code_scan(
        &mut self,
        req: &CodeScanIngestRequest,
    ) -> AbrialResult<CodeScanIngestReport> {
        if req.files.is_empty() {
            return Err(AbrialError::Schema(
                "At least one source file is required for ingest_code_scan".to_string(),
            ));
        }
        let version = if req.version.trim().is_empty() {
            "v1".to_string()
        } else {
            req.version.trim().to_string()
        };
        let actor_id = if req.actor_id.trim().is_empty() {
            "code_scanner"
        } else {
            req.actor_id.trim()
        };

        let scan = code_structural_match(
            &req.files,
            &StructuralMatchOptions {
                custom_pattern: req.custom_pattern.clone(),
                inside_scope: req.inside_scope.clone(),
                service_name: req.service_name.clone(),
            },
        )?;

        // Check CodeSourceAnchor drift before updating schema/facts
        let mut changed_anchors = Vec::new();
        if req.check_anchor_impact {
            let existing = self.collect_existing_code_anchors();
            for m in &scan.matches {
                let key = (m.file.clone(), m.anchor.clone());
                if let Some(old_h) = existing.get(&key) {
                    if old_h != &m.snippet_sha256 {
                        changed_anchors.push(ChangedAnchorInfo {
                            file: m.file.clone(),
                            anchor: m.anchor.clone(),
                            old_hash: old_h.clone(),
                            new_hash: m.snippet_sha256.clone(),
                            affected_direct_count: 1,
                            affected_derived_count: 0,
                            marked_stale_count: 1,
                        });
                    }
                }
            }
        }

        self.ensure_code_scan_schema()?;

        // Append deterministic Stage 1 -> Stage 2 trace into L1 Dialog Stream
        let _ = self.dialog4_say(
            ActorKind::Machine,
            actor_id,
            &format!(
                "CodeScan ({}, {} files): Stage1 raw={} -> Stage2 confirmed={} (rejected {} comment/string FPs, {}%), drifted_anchors={}.",
                version,
                scan.files_scanned,
                scan.stage1_raw_candidates,
                scan.stage2_confirmed_matches,
                scan.rejected_false_positives,
                scan.false_positive_reduction_pct,
                changed_anchors.len()
            ),
            req.timestamp,
            None,
            vec!["code_scan".to_string(), "stage15".to_string()],
        );

        let mut planted_l2_cell_ids = Vec::new();
        let mut asserted_facts_count = 0usize;
        let mut warnings = scan.macro_or_dynamic_warnings.clone();

        for m in &scan.matches {
            let svc_raw = m
                .captures
                .get("SERVICE")
                .map(String::as_str)
                .unwrap_or("Service");
            let svc_ident = sanitize_code_ident(svc_raw, "Svc");

            let (row_label, col_label, title, ddl, note) = match m.category.as_str() {
                "rest_endpoint" => {
                    let method = m
                        .captures
                        .get("METHOD")
                        .map(String::as_str)
                        .unwrap_or("ANY");
                    let path = m.captures.get("PATH").map(String::as_str).unwrap_or("/");
                    let handler = m
                        .captures
                        .get("HANDLER")
                        .map(String::as_str)
                        .unwrap_or("handler");
                    let ep_ident = sanitize_code_ident(&format!("EP_{method}_{path}"), "EP");
                    let ddl = format!(
                        "{svc_ident}:CodeService\n{ep_ident}:CodeEndpoint\nCodeExposesApi({svc_ident}, {ep_ident}, \"{}\", \"{}\", \"{}\", \"{}\", \"extracted_code\")\nCodeSourceAnchor({svc_ident}, \"{}\", \"{}\", \"{}\", \"{}\", \"{}\")",
                        esc_ddl(method),
                        esc_ddl(path),
                        esc_ddl(handler),
                        esc_ddl(&version),
                        esc_ddl(&ep_ident),
                        esc_ddl(&m.file),
                        esc_ddl(&m.anchor),
                        esc_ddl(&version),
                        esc_ddl(&m.snippet_sha256),
                    );
                    (
                        svc_ident.clone(),
                        ep_ident,
                        format!("{} {} ({})", method, path, m.file),
                        ddl,
                        format!(
                            "Rule {} @ {}:L{} [status=extracted_code]",
                            m.rule_id, m.file, m.line
                        ),
                    )
                }
                "kafka_producer" | "kafka_consumer" => {
                    let topic = m
                        .captures
                        .get("TOPIC")
                        .map(String::as_str)
                        .unwrap_or("unknown_topic");
                    let handler = m
                        .captures
                        .get("HANDLER")
                        .map(String::as_str)
                        .unwrap_or("handler");
                    let topic_ident = sanitize_code_ident(&format!("Topic_{topic}"), "Topic");
                    let link = if m.category == "kafka_producer" {
                        "CodeProducesTopic"
                    } else {
                        "CodeConsumesTopic"
                    };
                    let ddl = format!(
                        "{svc_ident}:CodeService\n{topic_ident}:CodeKafkaTopic\n{link}({svc_ident}, {topic_ident}, \"{}\", \"{}\", \"extracted_code\")\nCodeSourceAnchor({svc_ident}, \"{}\", \"{}\", \"{}\", \"{}\", \"{}\")",
                        esc_ddl(handler),
                        esc_ddl(&version),
                        esc_ddl(&topic_ident),
                        esc_ddl(&m.file),
                        esc_ddl(&m.anchor),
                        esc_ddl(&version),
                        esc_ddl(&m.snippet_sha256),
                    );
                    (
                        svc_ident.clone(),
                        topic_ident,
                        format!("{link}: {topic} ({})", m.file),
                        ddl,
                        format!(
                            "Rule {} @ {}:L{} [status=extracted_code]",
                            m.rule_id, m.file, m.line
                        ),
                    )
                }
                _ => {
                    let target = m
                        .captures
                        .values()
                        .next()
                        .map(String::as_str)
                        .unwrap_or("match");
                    let ep_ident = sanitize_code_ident(&format!("Match_{target}"), "Match");
                    let ddl = format!(
                        "{svc_ident}:CodeService\nCodeSourceAnchor({svc_ident}, \"{}\", \"{}\", \"{}\", \"{}\", \"{}\")",
                        esc_ddl(&ep_ident),
                        esc_ddl(&m.file),
                        esc_ddl(&m.anchor),
                        esc_ddl(&version),
                        esc_ddl(&m.snippet_sha256),
                    );
                    (
                        svc_ident.clone(),
                        ep_ident,
                        format!("Custom match @ {}:L{}", m.file, m.line),
                        ddl,
                        format!("Custom pattern @ {}:L{}", m.file, m.line),
                    )
                }
            };

            match req.mode {
                IngestMode::DraftL2 => {
                    match self.dialog4_plant_cell(
                        &row_label,
                        &col_label,
                        &title,
                        &ddl,
                        &note,
                        Vec::new(),
                        actor_id,
                        ActorKind::Machine,
                        req.timestamp,
                    ) {
                        Ok(cell) => planted_l2_cell_ids.push(cell.cell_id),
                        Err(e) => warnings.push(format!("Skipped L2 cell '{}': {e}", m.anchor)),
                    }
                }
                IngestMode::AssertDirect => match load_ddl(self, &ddl, false) {
                    Ok(rep) => asserted_facts_count += rep.facts_loaded,
                    Err(e) => warnings.push(format!("Skipped direct match '{}': {e}", m.anchor)),
                },
            }
        }

        Ok(CodeScanIngestReport {
            version,
            mode: req.mode,
            scan,
            planted_l2_cell_ids,
            asserted_facts_count,
            changed_anchors,
            warnings,
        })
    }
}

// =============================================================================
// JSON Parsing & Serialization Helpers
// =============================================================================

pub fn parse_code_files_json(v: &JsonValue) -> Result<Vec<CodeFileInput>, String> {
    let arr = v.as_array().ok_or_else(|| {
        "Field 'files' must be a JSON array of {path, content, language?}".to_string()
    })?;
    let mut out = Vec::with_capacity(arr.len());
    for (i, item) in arr.iter().enumerate() {
        let path = item
            .get("path")
            .or_else(|| item.get("filename"))
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("files[{i}] missing 'path'"))?
            .to_string();
        let content = item
            .get("content")
            .and_then(JsonValue::as_str)
            .ok_or_else(|| format!("files[{i}] missing 'content'"))?
            .to_string();
        let lang_raw = item
            .get("language")
            .and_then(JsonValue::as_str)
            .unwrap_or("auto");
        let language = CodeLanguage::parse(lang_raw)
            .ok_or_else(|| format!("files[{i}] unsupported language '{lang_raw}'"))?;
        out.push(CodeFileInput {
            path,
            content,
            language,
        });
    }
    if out.is_empty() {
        return Err("Field 'files' cannot be empty".to_string());
    }
    Ok(out)
}

pub fn code_grep_scope_report_to_json(r: &CodeGrepScopeReport) -> String {
    let ms: Vec<String> = r
        .matches
        .iter()
        .map(|m| {
            let hits: Vec<String> = m.hit_lines.iter().map(|n| n.to_string()).collect();
            let chits: Vec<String> = m.comment_only_lines.iter().map(|n| n.to_string()).collect();
            let scopes: Vec<String> = m.enclosing_scopes.iter().map(|s| json_str(s)).collect();
            format!(
                "{{\"path\":{},\"language\":{},\"content_sha256\":{},\"hit_lines\":[{}],\"comment_only_lines\":[{}],\"enclosing_scopes\":[{}],\"rendered_context\":{}}}",
                json_str(&m.path),
                json_str(m.language.as_str()),
                json_str(&m.content_sha256),
                hits.join(","),
                chits.join(","),
                scopes.join(","),
                json_str(&m.rendered_context)
            )
        })
        .collect();
    format!(
        "{{\"pattern\":{},\"ignore_case\":{},\"exclude_comments\":{},\"files_scanned\":{},\"files_matched\":{},\"total_hit_lines\":{},\"false_positive_comment_hits\":{},\"matches\":[{}]}}",
        json_str(&r.pattern),
        r.ignore_case,
        r.exclude_comments,
        r.files_scanned,
        r.files_matched,
        r.total_hit_lines,
        r.false_positive_comment_hits,
        ms.join(",")
    )
}

pub fn structural_scan_report_to_json(r: &StructuralScanReport) -> String {
    let ms: Vec<String> = r
        .matches
        .iter()
        .map(|m| {
            let caps: Vec<String> = m
                .captures
                .iter()
                .map(|(k, v)| format!("{}:{}", json_str(k), json_str(v)))
                .collect();
            let ws: Vec<String> = m.warnings.iter().map(|w| json_str(w)).collect();
            format!(
                "{{\"rule_id\":{},\"category\":{},\"language\":{},\"file\":{},\"line\":{},\"enclosing_scope\":{},\"anchor\":{},\"snippet_sha256\":{},\"captures\":{{{}}},\"raw_line\":{},\"context_preview\":{},\"warnings\":[{}]}}",
                json_str(&m.rule_id),
                json_str(&m.category),
                json_str(m.language.as_str()),
                json_str(&m.file),
                m.line,
                json_str(&m.enclosing_scope),
                json_str(&m.anchor),
                json_str(&m.snippet_sha256),
                caps.join(","),
                json_str(&m.raw_line),
                json_str(&m.context_preview),
                ws.join(",")
            )
        })
        .collect();
    let warns: Vec<String> = r
        .macro_or_dynamic_warnings
        .iter()
        .map(|w| json_str(w))
        .collect();
    format!(
        "{{\"files_scanned\":{},\"stage1_raw_candidates\":{},\"stage2_confirmed_matches\":{},\"rejected_false_positives\":{},\"false_positive_reduction_pct\":{},\"rag_fallback_recommended\":{},\"macro_or_dynamic_warnings\":[{}],\"matches\":[{}]}}",
        r.files_scanned,
        r.stage1_raw_candidates,
        r.stage2_confirmed_matches,
        r.rejected_false_positives,
        r.false_positive_reduction_pct,
        r.rag_fallback_recommended,
        warns.join(","),
        ms.join(",")
    )
}

pub fn code_scan_ingest_report_to_json(r: &CodeScanIngestReport) -> String {
    let l2: Vec<String> = r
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
        "{{\"version\":{},\"mode\":{},\"planted_l2_count\":{},\"asserted_facts_count\":{},\"changed_anchors_count\":{},\"planted_l2_cell_ids\":[{}],\"changed_anchors\":[{}],\"warnings\":[{}],\"scan\":{}}}",
        json_str(&r.version),
        json_str(r.mode.as_str()),
        r.planted_l2_cell_ids.len(),
        r.asserted_facts_count,
        r.changed_anchors.len(),
        l2.join(","),
        changed.join(","),
        warns.join(","),
        structural_scan_report_to_json(&r.scan)
    )
}

/// Exposes default code-scan schema DDL for diagnostics/documentation.
pub fn code_scan_schema_ddl() -> &'static str {
    CODE_SCAN_SCHEMA_DDL
}

/// Reference description of Stage 1 -> Stage 2 built-in language patterns.
pub fn code_scan_supported_languages_json() -> String {
    let items: Vec<String> = [
        (
            "go",
            "Gin/Echo/net-http routes, Sarama Kafka, dynamic loop warning",
        ),
        (
            "kotlin",
            "Spring @Get/@PostMapping, Ktor routing, KafkaTemplate.send, @KafkaListener",
        ),
        (
            "php",
            "Laravel Route::*, Symfony #[Route], KafkaProducer::send",
        ),
        (
            "ruby",
            "Rails routes + resources metaprogramming warning, ruby-kafka",
        ),
        (
            "elixir",
            "Phoenix Router, KafkaEx.produce, compile-time GenConsumer macro warning",
        ),
        (
            "rust",
            "Abrial router arms, Actix/Rocket #[get/#[post]] attributes",
        ),
        (
            "typescript",
            "Express/Fastify router.get/post, KafkaJS producer.send/subscribe",
        ),
        (
            "python",
            "FastAPI/Flask @app.get/@app.post/@app.route decorators",
        ),
    ]
    .iter()
    .map(|(l, desc)| {
        format!(
            "{{\"language\":{},\"patterns\":{},\"note\":{}}}",
            json_str(l),
            json_str(desc),
            json_opt_str(None)
        )
    })
    .collect();
    format!("[{}]", items.join(","))
}
