//! Two-level parser for Abris 1 macro templates (`<#...>`) and Lisp-like expressions (`(...)`).

use crate::ast::{is_compound_op, Arg, BinOp, CallHead, Expr, Template, TemplateNode};

/// Parse error with byte offset and human-readable message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub offset: usize,
    pub message: String,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "macro parse error at byte {}: {}",
            self.offset, self.message
        )
    }
}

impl std::error::Error for ParseError {}

/// Parses an Abris 1 macro template containing verbatim text and `<#...>` macro tags.
pub fn parse_template(input: &str) -> Result<Template, ParseError> {
    let mut pos = 0;
    let (tpl, _) = parse_template_until(input, &mut pos, false, false)?;
    Ok(tpl)
}

/// Parses an Abris 1 expression (the inside of `(...)` or `<#...>`).
pub fn parse_expr(input: &str) -> Result<Expr, ParseError> {
    let tokens = tokenize_expr(input)?;
    let mut p = ExprParser {
        tokens: &tokens,
        pos: 0,
    };
    p.parse_pipeline(StopKind::Eof)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StopReason {
    Eof,
    CloseTag,
    ElseTag,
}

fn parse_template_until(
    input: &str,
    pos: &mut usize,
    stop_on_close: bool,
    stop_on_else: bool,
) -> Result<(Template, StopReason), ParseError> {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut nodes = Vec::new();
    let mut text_start = *pos;

    while *pos < len {
        if bytes[*pos] == b'<' && *pos + 1 < len && bytes[*pos + 1] == b'#' {
            if *pos > text_start {
                nodes.push(TemplateNode::Text(input[text_start..*pos].to_string()));
            }
            let tag_start = *pos;
            *pos += 2;

            // Closing tag: `<#/...>`
            if *pos < len && bytes[*pos] == b'/' {
                let end = scan_tag_end(input, *pos)?;
                *pos = end;
                if stop_on_close {
                    return Ok((Template { nodes }, StopReason::CloseTag));
                }
                // Ignore stray `<#/>` at top level.
                text_start = *pos;
                continue;
            }

            let inner_start = *pos;
            let end = scan_tag_end(input, *pos)?;
            let inner_end = end.saturating_sub(1); // before closing `>`
            let inner = &input[inner_start..inner_end];
            *pos = end;

            let trimmed = strip_comments_trim(inner);
            if trimmed == "ELSE" && stop_on_else {
                return Ok((Template { nodes }, StopReason::ElseTag));
            }
            if trimmed == "BREAK" {
                nodes.push(TemplateNode::Break);
                text_start = *pos;
                continue;
            }

            let expr = parse_expr(inner).map_err(|e| ParseError {
                offset: tag_start + 2 + e.offset,
                message: e.message,
            })?;

            if let Expr::Call {
                head: CallHead::Name(ref op),
                ref args,
            } = expr
            {
                if is_compound_op(op) {
                    let force_compound = op == "MACRO" || op == "XXX";
                    let should_be_compound = force_compound
                        || (!is_inline_functional_call(op, args)
                            && has_matching_close_tag(input, *pos));
                    if should_be_compound {
                        // For `<#MACRO ...>\n`, strip one immediate newline after the header tag
                        // so multi-line macro definitions match `abrisman.htm:642-657` cleanly.
                        if op == "MACRO" {
                            if *pos < len && bytes[*pos] == b'\r' {
                                *pos += 1;
                            }
                            if *pos < len && bytes[*pos] == b'\n' {
                                *pos += 1;
                            }
                        }
                        let allow_else = op == "IF" || op == "IFNOT";
                        let (body, reason) = parse_template_until(input, pos, true, allow_else)?;
                        let else_body = if reason == StopReason::ElseTag {
                            let (eb, _) = parse_template_until(input, pos, true, false)?;
                            Some(eb)
                        } else {
                            None
                        };
                        nodes.push(TemplateNode::Compound {
                            op: op.clone(),
                            args: args.clone(),
                            body,
                            else_body,
                        });
                        text_start = *pos;
                        continue;
                    }
                }
            }

            nodes.push(TemplateNode::Tag(expr));
            text_start = *pos;
        } else {
            *pos += 1;
        }
    }

    if *pos > text_start {
        nodes.push(TemplateNode::Text(input[text_start..*pos].to_string()));
    }
    Ok((Template { nodes }, StopReason::Eof))
}

/// Scans forward from just after `<#` to the byte right after the matching closing `>`,
/// respecting balanced `(...)`, `<...>`, `"..."` (with `""`), and `//` / `/* */` comments.
fn scan_tag_end(input: &str, start: usize) -> Result<usize, ParseError> {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = start;
    let mut paren_depth: usize = 0;
    let mut angle_depth: usize = 0;

    while i < len {
        let b = bytes[i];
        match b {
            b'"' => {
                i += 1;
                while i < len {
                    if bytes[i] == b'"' {
                        if i + 1 < len && bytes[i + 1] == b'"' {
                            i += 2;
                            continue;
                        }
                        i += 1;
                        break;
                    }
                    if bytes[i] == b'\n' {
                        // Unterminated quote ends at newline (`abrisman.htm:782`).
                        break;
                    }
                    i += 1;
                }
            }
            b'/' if i + 1 < len && bytes[i + 1] == b'/' => {
                i += 2;
                while i < len && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if i + 1 < len && bytes[i + 1] == b'*' => {
                i += 2;
                while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i = (i + 2).min(len);
            }
            b'(' => {
                paren_depth += 1;
                i += 1;
            }
            b')' => {
                paren_depth = paren_depth.saturating_sub(1);
                i += 1;
            }
            b'<' => {
                angle_depth += 1;
                i += 1;
            }
            b'>' => {
                if paren_depth == 0 && angle_depth == 0 {
                    return Ok(i + 1);
                }
                angle_depth = angle_depth.saturating_sub(1);
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }
    Err(ParseError {
        offset: start.saturating_sub(2),
        message: "unterminated `<#...>` macro tag".to_string(),
    })
}

/// Returns `true` when a compound-capable operator is invoked in its single-tag functional form
/// (e.g., `<#IF (cond) "a" "b">`, `<#FOR init cond iter body>`, `<#FOREACH AN=X RET=(NAME)>`),
/// so it must NOT consume an enclosing loop's `<#/>` closing tag.
fn is_inline_functional_call(op: &str, args: &[Arg]) -> bool {
    if matches!(op, "MACRO" | "XXX" | "PORTION") {
        return false;
    }
    let has_named = |key: &str| {
        args.iter()
            .any(|a| matches!(a, Arg::Named { name, .. } if name == key))
    };
    if has_named("RET") {
        return true;
    }
    let pos_count = args
        .iter()
        .filter(|a| matches!(a, Arg::Positional(_)))
        .count();
    match op {
        "IF" | "IFNOT" => pos_count >= 2,
        "FOR" => pos_count >= 4,
        "WHILE" => pos_count >= 2,
        "SCAN" => {
            if has_named("TEXT")
                || has_named("KEYFILE")
                || has_named("FILELIST")
                || has_named("FILE")
            {
                pos_count >= 1
            } else {
                pos_count >= 2
            }
        }
        "FOREACH" | "FORALLOBJ" | "FORASP" | "FORLINE" => {
            if has_named("A") || has_named("AN") {
                pos_count >= 1
            } else {
                pos_count >= 2
            }
        }
        "FORCLASSES" => pos_count >= 1,
        "FOROBJ" => {
            if has_named("O") || (has_named("N") && has_named("C")) {
                pos_count >= 1
            } else {
                pos_count >= 2
            }
        }
        "FORALLASP" | "FORNEMPASP" => {
            if has_named("O") || has_named("N") {
                pos_count >= 1
            } else {
                pos_count == 1 || pos_count >= 3
            }
        }
        "FORDB" => {
            if has_named("D") {
                pos_count >= 1
            } else {
                pos_count >= 2
            }
        }
        "HREF" => pos_count >= 2,
        _ => false,
    }
}

/// Lookahead check determining whether a matching `<#/>` exists ahead in `input[start..]`.
fn has_matching_close_tag(input: &str, start: usize) -> bool {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = start;
    let mut depth: usize = 0;

    while i < len {
        if bytes[i] == b'<' && i + 1 < len && bytes[i + 1] == b'#' {
            i += 2;
            if i < len && bytes[i] == b'/' {
                let Ok(end) = scan_tag_end(input, i) else {
                    return false;
                };
                if depth == 0 {
                    return true;
                }
                depth -= 1;
                i = end;
                continue;
            }
            let inner_start = i;
            let Ok(end) = scan_tag_end(input, i) else {
                return false;
            };
            let inner = &input[inner_start..end.saturating_sub(1)];
            if let Some(op) = leading_op_name(inner) {
                if is_compound_op(&op) {
                    let is_inline = match parse_expr(inner) {
                        Ok(Expr::Call {
                            head: CallHead::Name(ref parsed_op),
                            ref args,
                        }) => is_inline_functional_call(parsed_op, args),
                        _ => false,
                    };
                    if !is_inline {
                        depth += 1;
                    }
                }
            }
            i = end;
        } else {
            i += 1;
        }
    }
    false
}

/// Extracts the leading identifier of a tag inner string if it is not followed by `=`.
fn leading_op_name(inner: &str) -> Option<String> {
    let s = strip_comments_trim(inner);
    let mut chars = s.chars();
    let first = chars.next()?;
    if !(first.is_ascii_alphabetic() || first == '_') {
        return None;
    }
    let mut name = String::new();
    name.push(first);
    let mut rest_idx = first.len_utf8();
    for ch in chars {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            name.push(ch);
            rest_idx += ch.len_utf8();
        } else {
            break;
        }
    }
    let rest = s[rest_idx..].trim_start();
    if rest.starts_with('=') {
        return None;
    }
    Some(name)
}

fn strip_comments_trim(s: &str) -> String {
    let bytes = s.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut out = String::new();
    while i < len {
        if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
        } else if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(len);
        } else {
            let ch = s[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out.trim().to_string()
}

// -----------------------------------------------------------------------------
// Expression Lexer & Recursive-Descent Parser
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
enum TokKind {
    LParen,
    RParen,
    TagOpen,    // <#
    AngleOpen,  // <
    AngleClose, // >
    Backslash,  // \ (newline literal)
    Eq,         // =
    BinOp(BinOp),
    Str(String),
    Word(String),
}

#[derive(Debug, Clone)]
struct Token {
    kind: TokKind,
    offset: usize,
}

fn tokenize_expr(input: &str) -> Result<Vec<Token>, ParseError> {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut out = Vec::new();

    while i < len {
        let b = bytes[i];
        // Whitespace
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // Line comment `// ...`
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        // Block comment `/* ... */`
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(len);
            continue;
        }

        let offset = i;
        match b {
            b'(' => {
                out.push(Token {
                    kind: TokKind::LParen,
                    offset,
                });
                i += 1;
            }
            b')' => {
                out.push(Token {
                    kind: TokKind::RParen,
                    offset,
                });
                i += 1;
            }
            b'<' => {
                if i + 1 < len && bytes[i + 1] == b'#' {
                    out.push(Token {
                        kind: TokKind::TagOpen,
                        offset,
                    });
                    i += 2;
                } else {
                    out.push(Token {
                        kind: TokKind::AngleOpen,
                        offset,
                    });
                    i += 1;
                }
            }
            b'>' => {
                out.push(Token {
                    kind: TokKind::AngleClose,
                    offset,
                });
                i += 1;
            }
            b'\\' => {
                out.push(Token {
                    kind: TokKind::Backslash,
                    offset,
                });
                i += 1;
            }
            b'=' => {
                out.push(Token {
                    kind: TokKind::Eq,
                    offset,
                });
                i += 1;
            }
            b';' => {
                out.push(Token {
                    kind: TokKind::BinOp(BinOp::Seq),
                    offset,
                });
                i += 1;
            }
            b',' => {
                out.push(Token {
                    kind: TokKind::BinOp(BinOp::Concat),
                    offset,
                });
                i += 1;
            }
            b'&' => {
                out.push(Token {
                    kind: TokKind::BinOp(BinOp::And),
                    offset,
                });
                i += 1;
            }
            b'|' => {
                out.push(Token {
                    kind: TokKind::BinOp(BinOp::Or),
                    offset,
                });
                i += 1;
            }
            b'+' => {
                out.push(Token {
                    kind: TokKind::BinOp(BinOp::Add),
                    offset,
                });
                i += 1;
            }
            b'-' => {
                let is_neg_literal = i + 1 < len
                    && bytes[i + 1].is_ascii_digit()
                    && (i == 0
                        || matches!(
                            bytes[i - 1],
                            b' ' | b'\t'
                                | b'\r'
                                | b'\n'
                                | b'('
                                | b'='
                                | b'<'
                                | b';'
                                | b','
                                | b'&'
                                | b'|'
                                | b'+'
                                | b'-'
                                | b'*'
                                | b'/'
                                | b'.'
                        ));
                if is_neg_literal {
                    let start = i;
                    i += 1;
                    while i < len {
                        if bytes[i].is_ascii_digit() {
                            i += 1;
                        } else if bytes[i] == b'.'
                            && i + 1 < len
                            && bytes[i + 1].is_ascii_digit()
                            && !input[start..i].contains('.')
                        {
                            i += 1;
                        } else {
                            break;
                        }
                    }
                    out.push(Token {
                        kind: TokKind::Word(input[start..i].to_string()),
                        offset,
                    });
                } else {
                    out.push(Token {
                        kind: TokKind::BinOp(BinOp::Sub),
                        offset,
                    });
                    i += 1;
                }
            }
            b'*' => {
                out.push(Token {
                    kind: TokKind::BinOp(BinOp::Mul),
                    offset,
                });
                i += 1;
            }
            b'/' => {
                out.push(Token {
                    kind: TokKind::BinOp(BinOp::Div),
                    offset,
                });
                i += 1;
            }
            b'.' => {
                out.push(Token {
                    kind: TokKind::BinOp(BinOp::On),
                    offset,
                });
                i += 1;
            }
            b'"' => {
                i += 1;
                let mut s = String::new();
                while i < len {
                    if bytes[i] == b'"' {
                        if i + 1 < len && bytes[i + 1] == b'"' {
                            s.push('"');
                            i += 2;
                            continue;
                        }
                        i += 1;
                        break;
                    }
                    if bytes[i] == b'\n' {
                        // Abris 1 terminates unclosed string literals at EOL (`abrisman.htm:782`).
                        break;
                    }
                    let ch = input[i..].chars().next().unwrap();
                    s.push(ch);
                    i += ch.len_utf8();
                }
                out.push(Token {
                    kind: TokKind::Str(s),
                    offset,
                });
            }
            _ => {
                let start = i;
                let starts_with_digit = b.is_ascii_digit();
                while i < len {
                    let ch = input[i..].chars().next().unwrap();
                    if is_word_char(ch) {
                        i += ch.len_utf8();
                    } else if starts_with_digit
                        && ch == '.'
                        && i + 1 < len
                        && bytes[i + 1].is_ascii_digit()
                        && !input[start..i].contains('.')
                    {
                        // Decimal literal like `3.14` (`abrisref.htm` MUL example).
                        i += 1;
                    } else {
                        break;
                    }
                }
                if i == start {
                    // Single non-delimiter symbol (e.g. inside REM or special word)
                    let ch = input[i..].chars().next().unwrap();
                    i += ch.len_utf8();
                }
                out.push(Token {
                    kind: TokKind::Word(input[start..i].to_string()),
                    offset,
                });
            }
        }
    }

    Ok(out)
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '#'
}

fn is_numeric_literal(w: &str) -> bool {
    let s = w.strip_prefix('-').unwrap_or(w);
    if s.is_empty() {
        return false;
    }
    let mut dot_seen = false;
    let mut digit_seen = false;
    for c in s.chars() {
        if c.is_ascii_digit() {
            digit_seen = true;
        } else if c == '.' && !dot_seen {
            dot_seen = true;
        } else {
            return false;
        }
    }
    digit_seen
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StopKind {
    Eof,
    RParen,
    AngleClose,
}

struct ExprParser<'a> {
    tokens: &'a [Token],
    pos: usize,
}

impl<'a> ExprParser<'a> {
    fn peek(&self) -> Option<&'a Token> {
        self.tokens.get(self.pos)
    }

    fn peek_next(&self) -> Option<&'a Token> {
        self.tokens.get(self.pos + 1)
    }

    fn at_stop(&self, stop: StopKind) -> bool {
        match self.peek().map(|t| &t.kind) {
            None => true,
            Some(TokKind::RParen) if stop == StopKind::RParen => true,
            Some(TokKind::AngleClose) if stop == StopKind::AngleClose => true,
            _ => false,
        }
    }

    fn parse_pipeline(&mut self, stop: StopKind) -> Result<Expr, ParseError> {
        let mut left = self.parse_segment(false, stop)?;
        while let Some(tok) = self.peek() {
            if let TokKind::BinOp(op) = tok.kind {
                self.pos += 1;
                let right = self.parse_segment(true, stop)?;
                left = Expr::BinOp {
                    op,
                    left: Box::new(left),
                    right: Box::new(right),
                };
            } else {
                break;
            }
        }
        Ok(left)
    }

    fn parse_segment(&mut self, after_binop: bool, stop: StopKind) -> Result<Expr, ParseError> {
        if self.at_stop(stop) || matches!(self.peek().map(|t| &t.kind), Some(TokKind::BinOp(_))) {
            return Ok(Expr::Empty);
        }

        let head = match self.peek().map(|t| &t.kind) {
            Some(TokKind::TagOpen) => {
                self.pos += 1;
                let inner = self.parse_pipeline(StopKind::AngleClose)?;
                self.expect_angle_close()?;
                CallHead::DynMacro(Box::new(inner))
            }
            Some(TokKind::AngleOpen) => {
                self.pos += 1;
                let inner = self.parse_pipeline(StopKind::AngleClose)?;
                self.expect_angle_close()?;
                CallHead::DynName(Box::new(inner))
            }
            Some(TokKind::Word(w)) => {
                let is_named_first = matches!(self.peek_next().map(|t| &t.kind), Some(TokKind::Eq));
                if is_named_first {
                    CallHead::Unnamed
                } else if is_numeric_literal(w) {
                    if after_binop || w.starts_with('-') || w.contains('.') {
                        // Bare integer/float after binary op (`(X+2)`, `(X+3.14)`) or signed/float
                        // literal (`-5`, `-3.14`, `3.14`) is always a literal value.
                        CallHead::Unnamed
                    } else {
                        let n = w.parse::<usize>().unwrap_or(0);
                        self.pos += 1;
                        CallHead::PositionalParam(n)
                    }
                } else {
                    let name = w.clone();
                    self.pos += 1;
                    // `REM` ignores everything until the matching closing delimiter.
                    if name == "REM" {
                        self.skip_rem_body(stop);
                        return Ok(Expr::Call {
                            head: CallHead::Name(name),
                            args: Vec::new(),
                        });
                    }
                    CallHead::Name(name)
                }
            }
            _ => CallHead::Unnamed,
        };

        let is_cat = matches!(&head, CallHead::Name(n) if n == "CAT");
        let mut args = Vec::new();
        while !self.at_stop(stop) {
            if let Some(TokKind::BinOp(op)) = self.peek().map(|t| &t.kind) {
                if is_cat && *op == BinOp::Concat {
                    // Inside `CAT`, `,` inserts an explicit line break (`abrisref.htm` 2.13).
                    self.pos += 1;
                    args.push(Arg::Named {
                        name: "__CAT_NL__".to_string(),
                        value: Expr::Empty,
                    });
                    continue;
                }
                break;
            }
            args.push(self.parse_arg(stop)?);
        }

        Ok(Expr::Call { head, args })
    }

    fn skip_rem_body(&mut self, stop: StopKind) {
        let mut paren_depth: usize = 0;
        let mut angle_depth: usize = 0;
        while let Some(tok) = self.peek() {
            match tok.kind {
                TokKind::LParen => {
                    paren_depth += 1;
                    self.pos += 1;
                }
                TokKind::RParen => {
                    if paren_depth == 0 && stop == StopKind::RParen {
                        break;
                    }
                    paren_depth = paren_depth.saturating_sub(1);
                    self.pos += 1;
                }
                TokKind::AngleOpen | TokKind::TagOpen => {
                    angle_depth += 1;
                    self.pos += 1;
                }
                TokKind::AngleClose => {
                    if angle_depth == 0 && stop == StopKind::AngleClose {
                        break;
                    }
                    angle_depth = angle_depth.saturating_sub(1);
                    self.pos += 1;
                }
                _ => {
                    self.pos += 1;
                }
            }
        }
    }

    fn parse_arg(&mut self, stop: StopKind) -> Result<Arg, ParseError> {
        if let Some(Token {
            kind: TokKind::Word(w),
            ..
        }) = self.peek()
        {
            if matches!(self.peek_next().map(|t| &t.kind), Some(TokKind::Eq)) {
                let name = w.clone();
                self.pos += 2; // consume `name` and `=`
                if self.at_stop(stop)
                    || matches!(self.peek().map(|t| &t.kind), Some(TokKind::BinOp(_)))
                {
                    return Ok(Arg::Named {
                        name,
                        value: Expr::Literal(String::new()),
                    });
                }
                let value = self.parse_arg_value(stop)?;
                return Ok(Arg::Named { name, value });
            }
        }
        Ok(Arg::Positional(self.parse_arg_value(stop)?))
    }

    fn parse_arg_value(&mut self, stop: StopKind) -> Result<Expr, ParseError> {
        let Some(tok) = self.peek() else {
            return Ok(Expr::Empty);
        };
        match &tok.kind {
            TokKind::Str(s) => {
                let v = s.clone();
                self.pos += 1;
                Ok(Expr::Literal(v))
            }
            TokKind::Backslash => {
                self.pos += 1;
                Ok(Expr::Literal("\n".to_string()))
            }
            TokKind::Word(w) => {
                let v = w.clone();
                self.pos += 1;
                Ok(Expr::Literal(v))
            }
            TokKind::LParen => {
                self.pos += 1;
                let expr = self.parse_pipeline(StopKind::RParen)?;
                if matches!(self.peek().map(|t| &t.kind), Some(TokKind::RParen)) {
                    self.pos += 1;
                }
                Ok(expr)
            }
            TokKind::TagOpen | TokKind::AngleOpen => {
                self.pos += 1;
                let expr = self.parse_pipeline(StopKind::AngleClose)?;
                self.expect_angle_close()?;
                Ok(expr)
            }
            TokKind::Eq => {
                // Lone `=` in value position treated as literal `"="`
                self.pos += 1;
                Ok(Expr::Literal("=".to_string()))
            }
            TokKind::RParen | TokKind::AngleClose | TokKind::BinOp(_) => {
                if self.at_stop(stop) {
                    Ok(Expr::Empty)
                } else {
                    let offset = tok.offset;
                    self.pos += 1;
                    Err(ParseError {
                        offset,
                        message: format!("unexpected token {:?}", tok.kind),
                    })
                }
            }
        }
    }

    fn expect_angle_close(&mut self) -> Result<(), ParseError> {
        if matches!(self.peek().map(|t| &t.kind), Some(TokKind::AngleClose)) {
            self.pos += 1;
        }
        Ok(())
    }
}
