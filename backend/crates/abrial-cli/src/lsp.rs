//! Zero-dependency JSON-RPC 2.0 Language Server Protocol (`abrial lsp`) for `.AB` DDL files (`C3`).
//! Implements `initialize`, `didOpen`, `didChange`, `didClose`, `publishDiagnostics`,
//! `hover`, `completion` (including context-aware `Role=` named roles), `definition`,
//! `documentSymbol`, `shutdown`, and `exit` over standard `Content-Length` stdio framing.

use abrial_core::ddl::ast::{Span, Statement};
use abrial_core::json::json_str;
use abrial_core::{
    load_statements, parse_ddl, parse_json, AbrialError, JsonValue, LinkType, Network, NucleoConfig,
};
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Write};

#[derive(Debug, Clone)]
struct SymbolLocation {
    name: String,
    kind: u32, // LSP SymbolKind (5=Class, 12=Function/Rule, 14=Constant/Obj, 23=Struct/Link, 24=Event/Prim)
    detail: String,
    line: usize, // 0-based
    col: usize,  // 0-based
}

struct DocState {
    text: String,
    network: Option<Network>,
    symbols: Vec<SymbolLocation>,
    decl_by_name: HashMap<String, SymbolLocation>,
}

struct LspServer {
    config: NucleoConfig,
    docs: HashMap<String, DocState>,
    shutdown_requested: bool,
}

impl LspServer {
    fn new(config: NucleoConfig) -> Self {
        Self {
            config,
            docs: HashMap::new(),
            shutdown_requested: false,
        }
    }

    fn analyze_document(&self, text: &str) -> (DocState, Vec<String>) {
        let mut diagnostics = Vec::new();
        let mut symbols = Vec::new();
        let mut decl_by_name = HashMap::new();

        let stmts = match parse_ddl(text) {
            Ok(s) => s,
            Err(e) => {
                let (line, col, msg) = error_location(&e);
                diagnostics.push(make_diagnostic(line, col, 1, "abrial-parser", &msg));
                return (
                    DocState {
                        text: text.to_string(),
                        network: None,
                        symbols,
                        decl_by_name,
                    },
                    diagnostics,
                );
            }
        };

        for stmt in &stmts {
            if let Some(sym) = statement_to_symbol(stmt) {
                decl_by_name
                    .entry(sym.name.clone())
                    .or_insert_with(|| sym.clone());
                symbols.push(sym);
            }
        }

        let mut net = match Network::with_config(self.config) {
            Ok(n) => n,
            Err(e) => {
                diagnostics.push(make_diagnostic(0, 0, 1, "abrial-core", &e.to_string()));
                return (
                    DocState {
                        text: text.to_string(),
                        network: None,
                        symbols,
                        decl_by_name,
                    },
                    diagnostics,
                );
            }
        };

        if let Err(e) = load_statements(&mut net, &stmts, false) {
            let (line, col, msg) = error_location(&e);
            diagnostics.push(make_diagnostic(line, col, 1, "abrial-schema", &msg));
        } else {
            // Surface static analysis warnings (non-stratified negation, rule conflicts, cycles).
            let report = net.analyze_rules();
            for cyc in &report.negative_cycles {
                let (line, col) = cyc
                    .first()
                    .and_then(|n| decl_by_name.get(n))
                    .map(|s| (s.line, s.col))
                    .unwrap_or((0, 0));
                diagnostics.push(make_diagnostic(
                    line,
                    col,
                    2,
                    "abrial-analysis",
                    &format!("Non-stratifiable negation cycle: {}", cyc.join(" -> ")),
                ));
            }
            for conf in &report.conflicts {
                let (line, col) = decl_by_name
                    .get(&conf.rule_a)
                    .map(|s| (s.line, s.col))
                    .unwrap_or((0, 0));
                diagnostics.push(make_diagnostic(
                    line,
                    col,
                    2,
                    "abrial-analysis",
                    &format!(
                        "Rule conflict on '{}' between '{}' and '{}': {}",
                        conf.target_relation, conf.rule_a, conf.rule_b, conf.reason
                    ),
                ));
            }
            for cyc in &report.rule_cycles {
                let (line, col) = cyc
                    .first()
                    .and_then(|n| decl_by_name.get(n))
                    .map(|s| (s.line, s.col))
                    .unwrap_or((0, 0));
                diagnostics.push(make_diagnostic(
                    line,
                    col,
                    2,
                    "abrial-analysis",
                    &format!("Mutual production rule cycle: {}", cyc.join(" -> ")),
                ));
            }
        }

        (
            DocState {
                text: text.to_string(),
                network: Some(net),
                symbols,
                decl_by_name,
            },
            diagnostics,
        )
    }

    fn handle_message<W: Write>(&mut self, msg: &JsonValue, out: &mut W) -> io::Result<bool> {
        let method = msg.get("method").and_then(JsonValue::as_str).unwrap_or("");
        let id_raw = msg.get("id").map(format_json_id);

        match method {
            "initialize" => {
                if let Some(id) = id_raw {
                    let result = format!(
                        "{{\"capabilities\":{{\"textDocumentSync\":1,\"hoverProvider\":true,\"definitionProvider\":true,\"documentSymbolProvider\":true,\"completionProvider\":{{\"triggerCharacters\":[\"(\",\",\",\":\",\"\\\\\",\"=\"]}}}},\"serverInfo\":{{\"name\":\"abrial-lsp\",\"version\":{}}}}}",
                        json_str(env!("CARGO_PKG_VERSION"))
                    );
                    write_lsp_message(
                        out,
                        &format!("{{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{result}}}"),
                    )?;
                }
            }
            "initialized" => {}
            "shutdown" => {
                self.shutdown_requested = true;
                if let Some(id) = id_raw {
                    write_lsp_message(
                        out,
                        &format!("{{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":null}}"),
                    )?;
                }
            }
            "exit" => {
                return Ok(false);
            }
            "textDocument/didOpen" => {
                if let Some(td) = msg.get("params").and_then(|p| p.get("textDocument")) {
                    if let (Some(uri), Some(text)) = (
                        td.get("uri").and_then(JsonValue::as_str),
                        td.get("text").and_then(JsonValue::as_str),
                    ) {
                        let (doc, diags) = self.analyze_document(text);
                        self.docs.insert(uri.to_string(), doc);
                        publish_diagnostics(out, uri, &diags)?;
                    }
                }
            }
            "textDocument/didChange" => {
                if let Some(params) = msg.get("params") {
                    let uri = params
                        .get("textDocument")
                        .and_then(|td| td.get("uri"))
                        .and_then(JsonValue::as_str);
                    let text = params
                        .get("contentChanges")
                        .and_then(JsonValue::as_array)
                        .and_then(|arr| arr.last())
                        .and_then(|c| c.get("text"))
                        .and_then(JsonValue::as_str);
                    if let (Some(uri), Some(text)) = (uri, text) {
                        let (doc, diags) = self.analyze_document(text);
                        self.docs.insert(uri.to_string(), doc);
                        publish_diagnostics(out, uri, &diags)?;
                    }
                }
            }
            "textDocument/didClose" => {
                if let Some(uri) = msg
                    .get("params")
                    .and_then(|p| p.get("textDocument"))
                    .and_then(|td| td.get("uri"))
                    .and_then(JsonValue::as_str)
                {
                    self.docs.remove(uri);
                    publish_diagnostics(out, uri, &[])?;
                }
            }
            "textDocument/hover" => {
                if let Some(id) = id_raw {
                    let res = self.handle_hover(msg.get("params"));
                    write_lsp_message(
                        out,
                        &format!("{{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{res}}}"),
                    )?;
                }
            }
            "textDocument/completion" => {
                if let Some(id) = id_raw {
                    let res = self.handle_completion(msg.get("params"));
                    write_lsp_message(
                        out,
                        &format!("{{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{res}}}"),
                    )?;
                }
            }
            "textDocument/definition" => {
                if let Some(id) = id_raw {
                    let res = self.handle_definition(msg.get("params"));
                    write_lsp_message(
                        out,
                        &format!("{{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{res}}}"),
                    )?;
                }
            }
            "textDocument/documentSymbol" => {
                if let Some(id) = id_raw {
                    let res = self.handle_document_symbols(msg.get("params"));
                    write_lsp_message(
                        out,
                        &format!("{{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{res}}}"),
                    )?;
                }
            }
            _ => {
                if let Some(id) = id_raw {
                    write_lsp_message(
                        out,
                        &format!(
                            "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"error\":{{\"code\":-32601,\"message\":{}}}}}",
                            json_str(&format!("Method not found: {method}"))
                        ),
                    )?;
                }
            }
        }
        Ok(true)
    }

    fn handle_hover(&self, params: Option<&JsonValue>) -> String {
        let Some((uri, line, col)) = extract_text_pos(params) else {
            return "null".to_string();
        };
        let Some(doc) = self.docs.get(uri) else {
            return "null".to_string();
        };
        let Some(word) = word_at_position(&doc.text, line, col) else {
            return "null".to_string();
        };

        let mut md: Option<String> = None;
        if let Some(ref net) = doc.network {
            if let Some(cid) = net.class_id(&word) {
                if let Some(cdef) = net.class_def(cid) {
                    let parents: Vec<String> = cdef
                        .parents
                        .iter()
                        .filter_map(|p| net.class_def(*p).map(|c| c.name.clone()))
                        .collect();
                    let isa_str = if parents.is_empty() {
                        String::new()
                    } else {
                        format!("\n- **ISA**: `{}`", parents.join(", "))
                    };
                    let genlk = cdef
                        .genlk_name
                        .as_deref()
                        .map(|g| format!("\n- **GENLK**: `{g}`"))
                        .unwrap_or_default();
                    let origin = if cdef.is_nucleo { "Nucleo " } else { "" };
                    md = Some(format!(
                        "**{origin}CLASS `{}`** (`CATEG={}`){isa_str}{genlk}",
                        cdef.name, cdef.categ
                    ));
                }
            } else if let Some(cp) = net.custom_primitive(&word) {
                let ins: Vec<String> = cp
                    .inputs
                    .iter()
                    .map(|p| format!("{}:{}", p.name, p.domain_name))
                    .collect();
                let doc_line = cp
                    .doc
                    .as_deref()
                    .map(|d| format!("\n\n{d}"))
                    .unwrap_or_default();
                md = Some(format!(
                    "**CUSTOM_PRIMITIVE `{}`**\n```abrial\nIN=({}) -> OUT={}:{}\nEXPR=\"{}\"\n```{doc_line}",
                    cp.name,
                    ins.join(", "),
                    cp.output.name,
                    cp.output.domain_name,
                    cp.expr
                ));
            } else if let Some(lid) = net.link_id(&word) {
                if let Some(ldef) = net.link_def(lid) {
                    let aspects: Vec<String> = ldef
                        .aspects
                        .iter()
                        .map(|a| format!("{}:{}", a.name, a.form.format_ddl()))
                        .collect();
                    let origin = if ldef.is_nucleo { "Nucleo " } else { "" };
                    md = Some(format!(
                        "**{origin}{} LINK `{}`**\n```abrial\n{}({})\n```",
                        ldef.ltype.as_str(),
                        ldef.name,
                        ldef.name,
                        aspects.join(", ")
                    ));
                }
            } else if let Some(rdef) = net.rules().find(|r| r.name == word) {
                md = Some(format!(
                    "**RULE `{}`** (`PRIORITY={}`, `ENABLED={}`, `{}` alternative(s))",
                    rdef.name,
                    rdef.ast.priority,
                    rdef.ast.enabled,
                    rdef.ast.alternatives.len()
                ));
            }
        }

        match md {
            Some(content) => format!(
                "{{\"contents\":{{\"kind\":\"markdown\",\"value\":{}}}}}",
                json_str(&content)
            ),
            None => "null".to_string(),
        }
    }

    fn handle_completion(&self, params: Option<&JsonValue>) -> String {
        let mut items: Vec<String> = Vec::new();
        let mut add_item = |label: &str, kind: u32, detail: &str, insert: Option<&str>| {
            let ins_part = match insert {
                Some(t) => format!(",\"insertText\":{}", json_str(t)),
                None => String::new(),
            };
            items.push(format!(
                "{{\"label\":{},\"kind\":{kind},\"detail\":{}{ins_part}}}",
                json_str(label),
                json_str(detail)
            ));
        };

        if let Some((uri, line, col)) = extract_text_pos(params) {
            if let Some(doc) = self.docs.get(uri) {
                if let Some(ref net) = doc.network {
                    // Context-aware named role completions when inside `RelName(...)`!
                    if let Some(enclosing_rel) = enclosing_call_name(&doc.text, line, col) {
                        if let Some(lid) = net.link_id(&enclosing_rel) {
                            if let Some(ldef) = net.link_def(lid) {
                                for asp in &ldef.aspects {
                                    add_item(
                                        &format!("{}=", asp.name),
                                        5, // Field
                                        &format!(
                                            "Role of {}.{} ({})",
                                            ldef.name,
                                            asp.name,
                                            asp.form.format_ddl()
                                        ),
                                        Some(&format!("{}=", asp.name)),
                                    );
                                }
                            }
                        }
                    }

                    // User + Nucleo classes
                    for c in net.classes() {
                        add_item(
                            &c.name,
                            7, // Class
                            &format!("CLASS ({})", c.categ),
                            None,
                        );
                    }
                    // Links & Custom Primitives
                    for l in net.links() {
                        let k = match l.ltype {
                            LinkType::Prim => 3, // Function
                            LinkType::Virt => 2, // Method
                            _ => 8,              // Interface/Relation
                        };
                        add_item(
                            &l.name,
                            k,
                            &format!("{} LINK (arity {})", l.ltype.as_str(), l.arity()),
                            None,
                        );
                    }
                }
            }
        }

        for kw in [
            "CLASS",
            "LINK",
            "RULE",
            "TEST",
            "PRIMITIVE",
            "PRIORITY",
            "ENABLED",
            "REQUIRE",
            "ENSURE",
            "KEY",
            "ISA",
            "CATEG",
            "GENLK",
            "ASSERT",
            "EVENT",
            "RETRACT",
            "EXPECT",
            "EXPECT_EMPTY",
            "EXPECT_ROLLBACK",
            "TITLE",
            "TITLR",
            "WIDE",
            "WIDER",
            "MASK",
            "NO_TXT",
            "BODYATR",
            "ROOTATR",
        ] {
            add_item(kw, 14, "Abrial DDL keyword", None);
        }

        format!("[{}]", items.join(","))
    }

    fn handle_definition(&self, params: Option<&JsonValue>) -> String {
        let Some((uri, line, col)) = extract_text_pos(params) else {
            return "null".to_string();
        };
        let Some(doc) = self.docs.get(uri) else {
            return "null".to_string();
        };
        let Some(word) = word_at_position(&doc.text, line, col) else {
            return "null".to_string();
        };
        let Some(sym) = doc.decl_by_name.get(&word) else {
            return "null".to_string();
        };
        let end_col = sym.col + sym.name.chars().count();
        format!(
            "{{\"uri\":{},\"range\":{{\"start\":{{\"line\":{},\"character\":{}}},\"end\":{{\"line\":{},\"character\":{}}}}}}}",
            json_str(uri),
            sym.line,
            sym.col,
            sym.line,
            end_col
        )
    }

    fn handle_document_symbols(&self, params: Option<&JsonValue>) -> String {
        let Some(uri) = params
            .and_then(|p| p.get("textDocument"))
            .and_then(|td| td.get("uri"))
            .and_then(JsonValue::as_str)
        else {
            return "[]".to_string();
        };
        let Some(doc) = self.docs.get(uri) else {
            return "[]".to_string();
        };
        let syms: Vec<String> = doc
            .symbols
            .iter()
            .map(|s| {
                let end_col = s.col + s.name.chars().count().max(1);
                let range = format!(
                    "{{\"start\":{{\"line\":{},\"character\":{}}},\"end\":{{\"line\":{},\"character\":{}}}}}",
                    s.line, s.col, s.line, end_col
                );
                format!(
                    "{{\"name\":{},\"detail\":{},\"kind\":{},\"range\":{range},\"selectionRange\":{range}}}",
                    json_str(&s.name),
                    json_str(&s.detail),
                    s.kind
                )
            })
            .collect();
        format!("[{}]", syms.join(","))
    }
}

/// Runs the LSP server loop reading JSON-RPC 2.0 frames from `stdin` and writing to `stdout`.
pub fn run_stdio_lsp(config: NucleoConfig) -> Result<(), String> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = stdout.lock();
    run_lsp_loop(config, &mut reader, &mut writer).map_err(|e| e.to_string())
}

pub fn run_lsp_loop<R: BufRead, W: Write>(
    config: NucleoConfig,
    reader: &mut R,
    writer: &mut W,
) -> io::Result<()> {
    let mut server = LspServer::new(config);
    while let Some(raw) = read_lsp_message(reader)? {
        let Ok(msg) = parse_json(&raw) else {
            continue;
        };
        if !server.handle_message(&msg, writer)? {
            break;
        }
    }
    let _ = server.shutdown_requested;
    Ok(())
}

fn read_lsp_message<R: BufRead>(reader: &mut R) -> io::Result<Option<String>> {
    let mut content_length: Option<usize> = None;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse::<usize>().ok();
            }
        }
    }
    let Some(len) = content_length else {
        return Ok(None);
    };
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    Ok(Some(String::from_utf8_lossy(&buf).into_owned()))
}

fn write_lsp_message<W: Write>(writer: &mut W, json_body: &str) -> io::Result<()> {
    let bytes = json_body.as_bytes();
    write!(writer, "Content-Length: {}\r\n\r\n", bytes.len())?;
    writer.write_all(bytes)?;
    writer.flush()
}

fn publish_diagnostics<W: Write>(writer: &mut W, uri: &str, diags: &[String]) -> io::Result<()> {
    let notif = format!(
        "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{{\"uri\":{},\"diagnostics\":[{}]}}}}",
        json_str(uri),
        diags.join(",")
    );
    write_lsp_message(writer, &notif)
}

fn make_diagnostic(line: usize, col: usize, severity: u32, source: &str, message: &str) -> String {
    format!(
        "{{\"range\":{{\"start\":{{\"line\":{line},\"character\":{col}}},\"end\":{{\"line\":{line},\"character\":{}}}}},\"severity\":{severity},\"source\":{},\"message\":{}}}",
        col + 1,
        json_str(source),
        json_str(message)
    )
}

fn format_json_id(v: &JsonValue) -> String {
    match v {
        JsonValue::Number(n) => format!("{}", *n as i64),
        JsonValue::String(s) => json_str(s),
        _ => "null".to_string(),
    }
}

fn span_to_zero_based(span: Span) -> (usize, usize) {
    (span.line.saturating_sub(1), span.col.saturating_sub(1))
}

fn error_location(err: &AbrialError) -> (usize, usize, String) {
    match err {
        AbrialError::Parse { line, col, message } => (
            line.saturating_sub(1),
            col.saturating_sub(1),
            message.clone(),
        ),
        other => (0, 0, other.to_string()),
    }
}

fn statement_to_symbol(stmt: &Statement) -> Option<SymbolLocation> {
    match stmt {
        Statement::ClassDecl(c) => {
            let (line, col) = span_to_zero_based(c.span);
            Some(SymbolLocation {
                name: c.name.clone(),
                kind: 5, // Class
                detail: "CLASS".to_string(),
                line,
                col,
            })
        }
        Statement::LinkDecl(l) => {
            let (line, col) = span_to_zero_based(l.span);
            Some(SymbolLocation {
                name: l.name.clone(),
                kind: 23, // Struct / Relation
                detail: format!("LINK ({} aspects)", l.aspects.len()),
                line,
                col,
            })
        }
        Statement::CustomPrimitive(cp) => {
            let (line, col) = span_to_zero_based(cp.span);
            Some(SymbolLocation {
                name: cp.def.name.clone(),
                kind: 12, // Function
                detail: format!("PRIMITIVE ({})", cp.def.expr),
                line,
                col,
            })
        }
        Statement::Association(a) => {
            let (line, col) = span_to_zero_based(a.span);
            Some(SymbolLocation {
                name: a.rel_name.clone(),
                kind: 6, // Method / VR
                detail: "VR clause".to_string(),
                line,
                col,
            })
        }
        Statement::Rule(r) => {
            let (line, col) = span_to_zero_based(r.span);
            Some(SymbolLocation {
                name: r.name.clone(),
                kind: 24, // Event / Rule
                detail: format!("RULE (priority={})", r.ast_priority_label()),
                line,
                col,
            })
        }
        Statement::Test(t) => {
            let (line, col) = span_to_zero_based(t.span);
            Some(SymbolLocation {
                name: t.name.clone(),
                kind: 12,
                detail: "TEST".to_string(),
                line,
                col,
            })
        }
        Statement::ObjectDecl(o) => {
            let (line, col) = span_to_zero_based(o.span);
            Some(SymbolLocation {
                name: o.path.join("\\"),
                kind: 14, // Constant / Object
                detail: format!("Object:{}", o.class_name),
                line,
                col,
            })
        }
        _ => None,
    }
}

trait RulePriorityLabel {
    fn ast_priority_label(&self) -> i32;
}

impl RulePriorityLabel for abrial_core::ddl::ast::RuleAst {
    fn ast_priority_label(&self) -> i32 {
        self.priority
    }
}

fn extract_text_pos(params: Option<&JsonValue>) -> Option<(&str, usize, usize)> {
    let p = params?;
    let uri = p.get("textDocument")?.get("uri")?.as_str()?;
    let pos = p.get("position")?;
    let line = pos.get("line")?.as_u64()? as usize;
    let col = pos.get("character")?.as_u64()? as usize;
    Some((uri, line, col))
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '-'
}

fn word_at_position(text: &str, line: usize, col: usize) -> Option<String> {
    let line_str = text.lines().nth(line)?;
    let chars: Vec<char> = line_str.chars().collect();
    if chars.is_empty() {
        return None;
    }
    let idx = col.min(chars.len().saturating_sub(1));
    let pivot = if is_ident_char(chars[idx]) {
        idx
    } else if idx > 0 && is_ident_char(chars[idx - 1]) {
        idx - 1
    } else {
        return None;
    };
    let mut start = pivot;
    while start > 0 && is_ident_char(chars[start - 1]) {
        start -= 1;
    }
    let mut end = pivot + 1;
    while end < chars.len() && is_ident_char(chars[end]) {
        end += 1;
    }
    Some(chars[start..end].iter().collect())
}

/// If the cursor `(line, col)` is inside `RelName(...)`, returns `Some("RelName")`.
fn enclosing_call_name(text: &str, line: usize, col: usize) -> Option<String> {
    let line_str = text.lines().nth(line)?;
    let chars: Vec<char> = line_str.chars().collect();
    let limit = col.min(chars.len());
    let mut depth = 0i32;
    for i in (0..limit).rev() {
        match chars[i] {
            ')' => depth += 1,
            '(' => {
                if depth == 0 {
                    // Read identifier immediately preceding '('
                    let mut end = i;
                    while end > 0 && chars[end - 1].is_whitespace() {
                        end -= 1;
                    }
                    let mut start = end;
                    while start > 0 && is_ident_char(chars[start - 1]) {
                        start -= 1;
                    }
                    if start < end {
                        return Some(chars[start..end].iter().collect());
                    }
                    return None;
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    None
}
