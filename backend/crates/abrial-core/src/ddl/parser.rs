use crate::ddl::ast::{
    AspectSpecAst, AssociationClause, ClassDeclAst, CondAtomAst, FactAst, LinkDeclAst,
    ObjectDeclAst, Quantifier, RuleAst, Span, Statement, StructDeclAst, TermAst, TestActionAst,
    TestCaseAst, TestExpectAst,
};
use crate::ddl::lexer::{tokenize, Token, TokenKind};
use crate::error::{AbrialError, AbrialResult};
use crate::ids::AspectType;

/// Parses a complete `.AB` DDL text into a sequence of AST statements.
pub fn parse_ddl(input: &str) -> AbrialResult<Vec<Statement>> {
    let tokens = tokenize(input)?;
    let mut parser = Parser { tokens, pos: 0 };
    parser.parse_program()
}

/// Parses a single query atom such as `Брат(Иван, X)` or `After(W1, W2)`.
pub fn parse_query_atom(input: &str) -> AbrialResult<CondAtomAst> {
    let tokens = tokenize(input)?;
    let mut parser = Parser { tokens, pos: 0 };
    parser.skip_newlines();
    let atom = parser.parse_cond_atom()?;
    parser.skip_newlines();
    if matches!(parser.peek().kind, TokenKind::Dot) {
        parser.advance();
        parser.skip_newlines();
    }
    if !matches!(parser.peek().kind, TokenKind::Eof) {
        let tok = parser.peek();
        return Err(AbrialError::Parse {
            line: tok.span.line,
            col: tok.span.col,
            message: format!("unexpected trailing token {:?}", tok.kind),
        });
    }
    Ok(atom)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        &self.tokens[self.pos.min(self.tokens.len() - 1)]
    }

    fn peek_at(&self, offset: usize) -> &Token {
        &self.tokens[(self.pos + offset).min(self.tokens.len() - 1)]
    }

    fn advance(&mut self) -> Token {
        let tok = self.peek().clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        tok
    }

    fn skip_newlines(&mut self) {
        while matches!(self.peek().kind, TokenKind::Newline) {
            self.advance();
        }
    }

    fn expect(&mut self, expected: TokenKind, desc: &str) -> AbrialResult<Token> {
        let tok = self.peek().clone();
        if tok.kind == expected {
            Ok(self.advance())
        } else {
            Err(AbrialError::Parse {
                line: tok.span.line,
                col: tok.span.col,
                message: format!("expected {desc}, found {:?}", tok.kind),
            })
        }
    }

    fn parse_program(&mut self) -> AbrialResult<Vec<Statement>> {
        let mut stmts = Vec::new();
        loop {
            self.skip_newlines();
            if matches!(self.peek().kind, TokenKind::Eof) {
                break;
            }
            stmts.push(self.parse_statement()?);
        }
        Ok(stmts)
    }

    fn parse_statement(&mut self) -> AbrialResult<Statement> {
        let start_span = self.peek().span;

        // Anonymous DATA/STRUCT declaration: `#42:ClassName`
        if let TokenKind::StructId(id) = self.peek().kind {
            self.advance();
            self.expect(TokenKind::Colon, "':' after anonymous object '#id'")?;
            let class_name = self.parse_name(true)?;
            return Ok(Statement::StructDecl(StructDeclAst {
                id,
                class_name,
                span: start_span,
            }));
        }

        let path = self.parse_path(true)?;

        match &self.peek().kind {
            TokenKind::Colon => {
                self.advance();
                let rhs = self.parse_name(true)?;
                match rhs.as_str() {
                    "CLASS" => {
                        let name = single_segment(&path, start_span, "CLASS")?;
                        self.parse_class_body(name, start_span)
                    }
                    "LINK" => {
                        let name = single_segment(&path, start_span, "LINK")?;
                        self.parse_link_body(name, start_span)
                    }
                    "RULE" => {
                        let name = single_segment(&path, start_span, "RULE")?;
                        self.parse_rule_body(name, start_span)
                    }
                    "TEST" if matches!(self.peek().kind, TokenKind::LParen) => {
                        let name = single_segment(&path, start_span, "TEST")?;
                        self.parse_test_body(name, start_span)
                    }
                    "PRIMITIVE" if matches!(self.peek().kind, TokenKind::LParen) => {
                        let name = single_segment(&path, start_span, "PRIMITIVE")?;
                        self.parse_primitive_body(name, start_span)
                    }
                    _ => Ok(Statement::ObjectDecl(ObjectDeclAst {
                        path,
                        class_name: rhs,
                        span: start_span,
                    })),
                }
            }
            TokenKind::LParen => {
                let rel_name = single_segment(&path, start_span, "relation")?;
                let (args, arg_roles) = self.parse_arg_list()?;
                // Peek past optional newlines? No: `:-` can be on same line or next line after `)`.
                let saved = self.pos;
                self.skip_newlines();
                if matches!(self.peek().kind, TokenKind::ColonDash) {
                    self.advance();
                    self.skip_newlines();
                    let body = self.parse_cond_list_until_dot()?;
                    Ok(Statement::Association(AssociationClause {
                        rel_name,
                        head_args: args,
                        head_roles: arg_roles,
                        body,
                        span: start_span,
                    }))
                } else {
                    self.pos = saved;
                    let meta = self.parse_optional_fact_meta()?;
                    // Optional trailing dot on fact
                    if matches!(self.peek().kind, TokenKind::Dot) {
                        self.advance();
                    }
                    Ok(Statement::Fact(FactAst {
                        rel_name,
                        args,
                        arg_roles,
                        meta,
                        span: start_span,
                    }))
                }
            }
            other => Err(AbrialError::Parse {
                line: self.peek().span.line,
                col: self.peek().span.col,
                message: format!(
                    "expected ':', '(' after '{}', found {other:?}",
                    path.join("\\")
                ),
            }),
        }
    }

    fn parse_class_body(&mut self, name: String, span: Span) -> AbrialResult<Statement> {
        let mut columns = Vec::new();
        let mut genlk = None;

        // `Work:CLASS` (without parentheses) is valid per `rules.htm:53`.
        if matches!(self.peek().kind, TokenKind::LParen) {
            self.advance();
            self.skip_newlines();
            if !matches!(self.peek().kind, TokenKind::RParen) {
                loop {
                    self.skip_newlines();
                    let first = self.parse_name(true)?;
                    if first == "GENLK" && matches!(self.peek().kind, TokenKind::Eq) {
                        self.advance();
                        let rel = self.parse_name(true)?;
                        genlk = Some(rel);
                    } else if matches!(self.peek().kind, TokenKind::Backslash) {
                        self.advance();
                        let asp = self.parse_name(true)?;
                        columns.push((first, asp));
                    } else {
                        // Shorthand column without explicit `Rel\` prefix (`ddl.htm:428`)
                        columns.push((String::new(), first));
                    }
                    self.skip_newlines();
                    if matches!(self.peek().kind, TokenKind::Comma) {
                        self.advance();
                    } else {
                        break;
                    }
                }
            }
            self.expect(TokenKind::RParen, "')' to close CLASS declaration")?;
        }

        Ok(Statement::ClassDecl(ClassDeclAst {
            name,
            columns,
            genlk,
            span,
        }))
    }

    fn parse_link_body(&mut self, name: String, span: Span) -> AbrialResult<Statement> {
        self.expect(TokenKind::LParen, "'(' to start LINK aspects")?;
        let mut aspects = Vec::new();
        let mut keys = Vec::new();

        self.skip_newlines();
        while !matches!(self.peek().kind, TokenKind::RParen | TokenKind::Eof) {
            self.skip_newlines();
            // Check for `KEY(asp1, asp2, ...)` inside LINK(...)
            if matches!(&self.peek().kind, TokenKind::Word(w) if w == "KEY")
                && matches!(self.peek_at(1).kind, TokenKind::LParen)
            {
                // Distinguish `KEY(A, B)` from an aspect named `KEY(X):Domain`.
                if !self.is_aspect_with_params() {
                    self.advance(); // consume KEY
                    self.advance(); // consume (
                    let mut key_fields = Vec::new();
                    self.skip_newlines();
                    while !matches!(self.peek().kind, TokenKind::RParen | TokenKind::Eof) {
                        key_fields.push(self.parse_name(true)?);
                        self.skip_newlines();
                        if matches!(self.peek().kind, TokenKind::Comma) {
                            self.advance();
                            self.skip_newlines();
                        } else {
                            break;
                        }
                    }
                    self.expect(TokenKind::RParen, "')' to close KEY(...)")?;
                    keys.push(key_fields);
                    self.skip_newlines();
                    if matches!(self.peek().kind, TokenKind::Comma) {
                        self.advance();
                        self.skip_newlines();
                    }
                    continue;
                }
            }

            let asp_name = self.parse_multiline_name()?;
            let mut param_names = Vec::new();
            // Optional VR parameter list on aspect: `Сотр(X):{&Подразделение}`
            if matches!(self.peek().kind, TokenKind::LParen) {
                self.advance();
                self.skip_newlines();
                while !matches!(self.peek().kind, TokenKind::RParen | TokenKind::Eof) {
                    param_names.push(self.parse_name(false)?);
                    self.skip_newlines();
                    if matches!(self.peek().kind, TokenKind::Comma) {
                        self.advance();
                        self.skip_newlines();
                    } else {
                        break;
                    }
                }
                self.expect(TokenKind::RParen, "')' to close aspect parameter list")?;
            }

            self.skip_newlines();
            self.expect(TokenKind::Colon, "':' after aspect name")?;
            let (aspect_type, hold, is_ref, is_source, domain_name) = self.parse_aspect_form()?;
            aspects.push(AspectSpecAst {
                name: asp_name,
                param_names,
                aspect_type,
                hold,
                is_ref,
                is_source,
                domain_name,
            });

            self.skip_newlines();
            if matches!(self.peek().kind, TokenKind::Comma) {
                self.advance();
                self.skip_newlines();
            } else {
                break;
            }
        }
        self.expect(TokenKind::RParen, "')' to close LINK declaration")?;

        Ok(Statement::LinkDecl(LinkDeclAst {
            name,
            aspects,
            keys,
            span,
        }))
    }

    /// Checks whether `Word(...)` at `self.pos` is followed by `:` (aspect parameter list rather than `KEY(...)`).
    fn is_aspect_with_params(&self) -> bool {
        let mut depth = 0usize;
        let mut idx = self.pos + 1;
        while idx < self.tokens.len() {
            match self.tokens[idx].kind {
                TokenKind::LParen => depth += 1,
                TokenKind::RParen => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return matches!(
                            self.tokens.get(idx + 1).map(|t| &t.kind),
                            Some(TokenKind::Colon)
                        );
                    }
                }
                TokenKind::Eof => return false,
                _ => {}
            }
            idx += 1;
        }
        false
    }

    fn parse_aspect_form(&mut self) -> AbrialResult<(AspectType, bool, bool, bool, String)> {
        let (aspect_type, close_tok) = match self.peek().kind {
            TokenKind::LBrace => {
                self.advance();
                (AspectType::Set, Some(TokenKind::RBrace))
            }
            TokenKind::LParen => {
                self.advance();
                (AspectType::List, Some(TokenKind::RParen))
            }
            TokenKind::LBracket => {
                self.advance();
                (AspectType::Target, Some(TokenKind::RBracket))
            }
            _ => (AspectType::Uniq, None),
        };

        let mut is_ref = false;
        let mut is_source = false;
        loop {
            match self.peek().kind {
                TokenKind::Amp => {
                    self.advance();
                    is_ref = true;
                }
                TokenKind::Star => {
                    self.advance();
                    is_source = true;
                    is_ref = true;
                }
                _ => break,
            }
        }

        let domain_name = self.parse_name(true)?;
        if let Some(close) = close_tok {
            let desc = match close {
                TokenKind::RBrace => "'}'",
                TokenKind::RParen => "')'",
                TokenKind::RBracket => "']'",
                _ => "closing delimiter",
            };
            self.expect(close, desc)?;
        }

        // Bare (no `&` and no `*`) and non-Target aspects are owning ("holding") aspects (`ddl.htm:267-271`).
        // Preserve explicit `is_ref` on `Target` so `[T]`, `[&T]`, and `[*T]` round-trip losslessly.
        let hold = !is_ref && !is_source && aspect_type != AspectType::Target;
        Ok((aspect_type, hold, is_ref, is_source, domain_name))
    }

    /// Checks whether a `RULE(...)` body begins with an optional directive preamble terminated by `;`
    /// before `=>` at parenthesis depth 0 (`PRIORITY=...`, `ENABLED=...`, `REQUIRE(...)`, `ENSURE(...)`).
    fn has_rule_directive_header(&self) -> bool {
        let mut depth = 0usize;
        let mut idx = self.pos;
        while idx < self.tokens.len() {
            match self.tokens[idx].kind {
                TokenKind::LParen => depth += 1,
                TokenKind::RParen => {
                    if depth == 0 {
                        return false;
                    }
                    depth -= 1;
                }
                TokenKind::Semicolon if depth == 0 => return true,
                TokenKind::FatArrow if depth == 0 => return false,
                TokenKind::Eof => return false,
                _ => {}
            }
            idx += 1;
        }
        false
    }

    fn parse_rule_body(&mut self, name: String, span: Span) -> AbrialResult<Statement> {
        self.expect(TokenKind::LParen, "'(' to start RULE")?;
        self.skip_newlines();

        let mut priority: i32 = 0;
        let mut enabled: bool = true;
        let mut require: Vec<CondAtomAst> = Vec::new();
        let mut ensure: Vec<CondAtomAst> = Vec::new();

        if self.has_rule_directive_header() {
            while !matches!(self.peek().kind, TokenKind::Semicolon | TokenKind::Eof) {
                let dtok = self.peek().clone();
                let dname = self.parse_name(false)?;
                match dname.to_ascii_uppercase().as_str() {
                    "PRIORITY" => {
                        self.expect(TokenKind::Eq, "'=' after PRIORITY")?;
                        let tok = self.peek().clone();
                        match tok.kind {
                            TokenKind::Int(v) => {
                                self.advance();
                                priority = i32::try_from(v).map_err(|_| AbrialError::Parse {
                                    line: tok.span.line,
                                    col: tok.span.col,
                                    message: format!("PRIORITY value {v} out of i32 range"),
                                })?;
                            }
                            _ => {
                                return Err(AbrialError::Parse {
                                    line: tok.span.line,
                                    col: tok.span.col,
                                    message: format!(
                                        "expected integer after PRIORITY=, found {:?}",
                                        tok.kind
                                    ),
                                });
                            }
                        }
                    }
                    "ENABLED" => {
                        self.expect(TokenKind::Eq, "'=' after ENABLED")?;
                        let tok = self.peek().clone();
                        let val = self.parse_name(false)?;
                        match val.to_ascii_lowercase().as_str() {
                            "true" | "1" => enabled = true,
                            "false" | "0" => enabled = false,
                            _ => {
                                return Err(AbrialError::Parse {
                                    line: tok.span.line,
                                    col: tok.span.col,
                                    message: format!(
                                        "expected 'true' or 'false' after ENABLED=, found '{val}'"
                                    ),
                                });
                            }
                        }
                    }
                    "REQUIRE" => {
                        let atoms = self.parse_parenthesized_cond_list("REQUIRE")?;
                        require.extend(atoms);
                    }
                    "ENSURE" => {
                        let atoms = self.parse_parenthesized_cond_list("ENSURE")?;
                        ensure.extend(atoms);
                    }
                    _ => {
                        return Err(AbrialError::Parse {
                            line: dtok.span.line,
                            col: dtok.span.col,
                            message: format!(
                                "unknown RULE directive '{dname}' (expected PRIORITY, ENABLED, REQUIRE, or ENSURE)"
                            ),
                        });
                    }
                }
                self.skip_newlines();
                if matches!(self.peek().kind, TokenKind::Comma) {
                    self.advance();
                    self.skip_newlines();
                } else {
                    break;
                }
            }
            self.expect(TokenKind::Semicolon, "';' after RULE directive preamble")?;
            self.skip_newlines();
        }

        // Parse LHS conditions until `=>`
        let mut lhs = Vec::new();
        while !matches!(self.peek().kind, TokenKind::FatArrow | TokenKind::Eof) {
            lhs.push(self.parse_cond_atom()?);
            self.skip_newlines();
            if matches!(self.peek().kind, TokenKind::Comma) {
                self.advance();
                self.skip_newlines();
            } else {
                break;
            }
        }
        self.expect(TokenKind::FatArrow, "'=>' in RULE")?;
        self.skip_newlines();

        // Parse one or more alternatives separated by `|`, terminated by `)` or `.` (`ddl.htm:665-666`).
        let mut alternatives = Vec::new();
        loop {
            let mut actions = Vec::new();
            self.skip_newlines();
            while !matches!(
                self.peek().kind,
                TokenKind::Pipe | TokenKind::RParen | TokenKind::Dot | TokenKind::Eof
            ) {
                actions.push(self.parse_cond_atom()?);
                self.skip_newlines();
                if matches!(self.peek().kind, TokenKind::Comma) {
                    self.advance();
                    self.skip_newlines();
                } else {
                    break;
                }
            }
            alternatives.push(actions);
            self.skip_newlines();
            if matches!(self.peek().kind, TokenKind::Pipe) {
                self.advance();
                self.skip_newlines();
            } else {
                break;
            }
        }

        match self.peek().kind {
            TokenKind::RParen => {
                self.advance();
                if matches!(self.peek().kind, TokenKind::Dot) {
                    self.advance();
                }
            }
            TokenKind::Dot => {
                self.advance();
            }
            _ => {
                let tok = self.peek();
                return Err(AbrialError::Parse {
                    line: tok.span.line,
                    col: tok.span.col,
                    message: format!(
                        "expected ')' or '.' to end RULE '{name}', found {:?}",
                        tok.kind
                    ),
                });
            }
        }

        Ok(Statement::Rule(RuleAst {
            name,
            priority,
            enabled,
            require,
            ensure,
            lhs,
            alternatives,
            span,
        }))
    }

    fn parse_parenthesized_cond_list(&mut self, label: &str) -> AbrialResult<Vec<CondAtomAst>> {
        self.expect(TokenKind::LParen, &format!("'(' to start {label}(...)"))?;
        self.skip_newlines();
        let mut atoms = Vec::new();
        while !matches!(self.peek().kind, TokenKind::RParen | TokenKind::Eof) {
            atoms.push(self.parse_cond_atom()?);
            self.skip_newlines();
            if matches!(self.peek().kind, TokenKind::Comma) {
                self.advance();
                self.skip_newlines();
            } else {
                break;
            }
        }
        self.expect(TokenKind::RParen, &format!("')' to close {label}(...)"))?;
        Ok(atoms)
    }

    fn parse_test_body(&mut self, name: String, span: Span) -> AbrialResult<Statement> {
        self.expect(TokenKind::LParen, "'(' to start TEST")?;
        self.skip_newlines();
        let mut actions = Vec::new();
        let mut expects = Vec::new();

        while !matches!(self.peek().kind, TokenKind::RParen | TokenKind::Eof) {
            let item_span = self.peek().span;
            let kw = self.parse_name(false)?;
            match kw.to_ascii_uppercase().as_str() {
                "ASSERT" => {
                    self.expect(TokenKind::LParen, "'(' after ASSERT")?;
                    self.skip_newlines();
                    let fact = self.parse_inline_fact()?;
                    self.skip_newlines();
                    self.expect(TokenKind::RParen, "')' after ASSERT(...)")?;
                    actions.push(TestActionAst::Assert(fact));
                }
                "EVENT" => {
                    self.expect(TokenKind::LParen, "'(' after EVENT")?;
                    self.skip_newlines();
                    let fact = self.parse_inline_fact()?;
                    self.skip_newlines();
                    self.expect(TokenKind::RParen, "')' after EVENT(...)")?;
                    actions.push(TestActionAst::Event(fact));
                }
                "RETRACT" => {
                    self.expect(TokenKind::LParen, "'(' after RETRACT")?;
                    self.skip_newlines();
                    let fact = self.parse_inline_fact()?;
                    self.skip_newlines();
                    self.expect(TokenKind::RParen, "')' after RETRACT(...)")?;
                    actions.push(TestActionAst::Retract(fact));
                }
                "EXPECT" => {
                    self.expect(TokenKind::LParen, "'(' after EXPECT")?;
                    self.skip_newlines();
                    let atom = self.parse_cond_atom()?;
                    self.skip_newlines();
                    self.expect(TokenKind::RParen, "')' after EXPECT(...)")?;
                    expects.push(TestExpectAst::QueryNonEmpty(atom));
                }
                "EXPECT_EMPTY" => {
                    self.expect(TokenKind::LParen, "'(' after EXPECT_EMPTY")?;
                    self.skip_newlines();
                    let atom = self.parse_cond_atom()?;
                    self.skip_newlines();
                    self.expect(TokenKind::RParen, "')' after EXPECT_EMPTY(...)")?;
                    expects.push(TestExpectAst::QueryEmpty(atom));
                }
                "EXPECT_ROLLBACK" => {
                    if matches!(self.peek().kind, TokenKind::LParen) {
                        self.advance();
                        self.skip_newlines();
                        self.expect(TokenKind::RParen, "')' after EXPECT_ROLLBACK(")?;
                    }
                    expects.push(TestExpectAst::Rollback);
                }
                _ => {
                    return Err(AbrialError::Parse {
                        line: item_span.line,
                        col: item_span.col,
                        message: format!(
                            "unknown TEST item '{kw}' (expected ASSERT, EVENT, RETRACT, EXPECT, EXPECT_EMPTY, or EXPECT_ROLLBACK)"
                        ),
                    });
                }
            }
            self.skip_newlines();
            if matches!(self.peek().kind, TokenKind::Comma) {
                self.advance();
                self.skip_newlines();
            } else {
                break;
            }
        }
        self.expect(TokenKind::RParen, "')' to close TEST")?;
        if matches!(self.peek().kind, TokenKind::Dot) {
            self.advance();
        }
        Ok(Statement::Test(TestCaseAst {
            name,
            actions,
            expects,
            span,
        }))
    }

    fn parse_primitive_body(&mut self, name: String, span: Span) -> AbrialResult<Statement> {
        use crate::custom_prim::{CustomPrimitiveDef, PrimParamSpec};
        use crate::ddl::ast::CustomPrimitiveAst;

        self.expect(TokenKind::LParen, "'(' to start PRIMITIVE")?;
        self.skip_newlines();

        let mut inputs: Vec<PrimParamSpec> = Vec::new();
        let mut output: Option<PrimParamSpec> = None;
        let mut multi = false;
        let mut expr: Option<String> = None;
        let mut doc: Option<String> = None;
        let mut version: i64 = 1;
        let mut author: Option<String> = None;

        while !matches!(self.peek().kind, TokenKind::RParen | TokenKind::Eof) {
            let item_span = self.peek().span;
            let key = self.parse_name(false)?;
            self.expect(TokenKind::Eq, &format!("'=' after PRIMITIVE field '{key}'"))?;
            self.skip_newlines();
            match key.to_ascii_uppercase().as_str() {
                "IN" => {
                    if matches!(self.peek().kind, TokenKind::LParen) {
                        self.advance();
                        self.skip_newlines();
                        while !matches!(self.peek().kind, TokenKind::RParen | TokenKind::Eof) {
                            let pname = self.parse_name(true)?;
                            self.expect(TokenKind::Colon, "':' in PRIMITIVE IN parameter")?;
                            let pdom = self.parse_name(true)?;
                            inputs.push(PrimParamSpec {
                                name: pname,
                                domain_name: pdom,
                            });
                            self.skip_newlines();
                            if matches!(self.peek().kind, TokenKind::Comma) {
                                self.advance();
                                self.skip_newlines();
                            } else {
                                break;
                            }
                        }
                        self.expect(TokenKind::RParen, "')' to close PRIMITIVE IN=(...)")?;
                    } else {
                        let pname = self.parse_name(true)?;
                        self.expect(TokenKind::Colon, "':' in PRIMITIVE IN parameter")?;
                        let pdom = self.parse_name(true)?;
                        inputs.push(PrimParamSpec {
                            name: pname,
                            domain_name: pdom,
                        });
                    }
                }
                "OUT" => {
                    let pname = self.parse_name(true)?;
                    self.expect(TokenKind::Colon, "':' in PRIMITIVE OUT parameter")?;
                    let pdom = self.parse_name(true)?;
                    output = Some(PrimParamSpec {
                        name: pname,
                        domain_name: pdom,
                    });
                }
                "MULTI" => {
                    let val = self.parse_name(false)?;
                    match val.to_ascii_lowercase().as_str() {
                        "true" | "1" | "yes" => multi = true,
                        "false" | "0" | "no" => multi = false,
                        _ => {
                            return Err(AbrialError::Parse {
                                line: item_span.line,
                                col: item_span.col,
                                message: format!(
                                    "invalid MULTI value '{val}' (expected true/false)"
                                ),
                            });
                        }
                    }
                }
                "EXPR" => match self.advance().kind {
                    TokenKind::Str(s) => expr = Some(s),
                    other => {
                        return Err(AbrialError::Parse {
                            line: item_span.line,
                            col: item_span.col,
                            message: format!("EXPR expects string literal, found {other:?}"),
                        });
                    }
                },
                "DOC" => match self.advance().kind {
                    TokenKind::Str(s) => doc = Some(s),
                    other => {
                        return Err(AbrialError::Parse {
                            line: item_span.line,
                            col: item_span.col,
                            message: format!("DOC expects string literal, found {other:?}"),
                        });
                    }
                },
                "AUTHOR" => match self.advance().kind {
                    TokenKind::Str(s) => author = Some(s),
                    other => {
                        return Err(AbrialError::Parse {
                            line: item_span.line,
                            col: item_span.col,
                            message: format!("AUTHOR expects string literal, found {other:?}"),
                        });
                    }
                },
                "VERSION" => match self.advance().kind {
                    TokenKind::Int(v) => version = v,
                    other => {
                        return Err(AbrialError::Parse {
                            line: item_span.line,
                            col: item_span.col,
                            message: format!("VERSION expects integer, found {other:?}"),
                        });
                    }
                },
                _ => {
                    return Err(AbrialError::Parse {
                        line: item_span.line,
                        col: item_span.col,
                        message: format!(
                            "unknown PRIMITIVE field '{key}' (expected IN, OUT, MULTI, EXPR, DOC, VERSION, AUTHOR)"
                        ),
                    });
                }
            }
            self.skip_newlines();
            if matches!(self.peek().kind, TokenKind::Comma) {
                self.advance();
                self.skip_newlines();
            } else {
                break;
            }
        }
        self.expect(TokenKind::RParen, "')' to close PRIMITIVE")?;
        if matches!(self.peek().kind, TokenKind::Dot) {
            self.advance();
        }

        let output = output.ok_or_else(|| AbrialError::Parse {
            line: span.line,
            col: span.col,
            message: format!("PRIMITIVE '{name}' is missing required OUT=Name:Class"),
        })?;
        let expr = expr.ok_or_else(|| AbrialError::Parse {
            line: span.line,
            col: span.col,
            message: format!("PRIMITIVE '{name}' is missing required EXPR=\"...\""),
        })?;

        Ok(Statement::CustomPrimitive(CustomPrimitiveAst {
            def: CustomPrimitiveDef {
                name,
                inputs,
                output,
                multi,
                expr,
                doc,
                version,
                author,
            },
            span,
        }))
    }

    fn parse_optional_fact_meta(&mut self) -> AbrialResult<Option<crate::ddl::ast::FactMetaAst>> {
        use crate::ddl::ast::FactMetaAst;
        if !matches!(self.peek().kind, TokenKind::At) {
            return Ok(None);
        }
        let mut meta = FactMetaAst::default();
        while matches!(self.peek().kind, TokenKind::At) {
            let at_span = self.peek().span;
            self.advance(); // '@'
            let tag = self.parse_name(false)?;
            self.expect(TokenKind::LParen, &format!("'(' after @{tag}"))?;
            match tag.to_ascii_uppercase().as_str() {
                "VALID" => {
                    let start = self.parse_signed_i64()?;
                    if matches!(self.peek().kind, TokenKind::Dot) {
                        self.advance();
                        self.expect(TokenKind::Dot, "'..' in @VALID(start..end)")?;
                    } else {
                        self.expect(TokenKind::Comma, "'..' or ',' in @VALID(start, end)")?;
                    }
                    let end = self.parse_signed_i64()?;
                    meta.valid_from = Some(start);
                    meta.valid_to = Some(end);
                }
                "TTL" => {
                    let secs = self.parse_signed_i64()?;
                    if secs < 0 {
                        return Err(AbrialError::Parse {
                            line: at_span.line,
                            col: at_span.col,
                            message: "@TTL seconds cannot be negative".to_string(),
                        });
                    }
                    meta.ttl_seconds = Some(secs as u64);
                    if matches!(self.peek().kind, TokenKind::Comma) {
                        self.advance();
                        match self.peek().kind.clone() {
                            TokenKind::Int(ts) => {
                                self.advance();
                                meta.created_at = Some(ts);
                                if matches!(self.peek().kind, TokenKind::Comma) {
                                    self.advance();
                                    if let TokenKind::Str(ev) = self.advance().kind {
                                        meta.on_expire_event = Some(ev);
                                    }
                                }
                            }
                            TokenKind::Str(ev) => {
                                self.advance();
                                meta.on_expire_event = Some(ev);
                            }
                            other => {
                                return Err(AbrialError::Parse {
                                    line: at_span.line,
                                    col: at_span.col,
                                    message: format!("unexpected token {other:?} in @TTL"),
                                });
                            }
                        }
                    }
                }
                "CONF" => {
                    let c = match self.advance().kind {
                        TokenKind::Num(f) => f,
                        TokenKind::Int(i) => i as f64,
                        other => {
                            return Err(AbrialError::Parse {
                                line: at_span.line,
                                col: at_span.col,
                                message: format!("@CONF expects number, found {other:?}"),
                            });
                        }
                    };
                    meta.confidence = Some(c.clamp(0.0, 1.0));
                }
                _ => {
                    return Err(AbrialError::Parse {
                        line: at_span.line,
                        col: at_span.col,
                        message: format!(
                            "unknown fact annotation '@{tag}' (expected @VALID, @TTL, or @CONF)"
                        ),
                    });
                }
            }
            self.expect(TokenKind::RParen, &format!("')' to close @{tag}(...)"))?;
        }
        Ok(Some(meta))
    }

    fn parse_signed_i64(&mut self) -> AbrialResult<i64> {
        let tok = self.advance();
        match tok.kind {
            TokenKind::Int(v) => Ok(v),
            other => Err(AbrialError::Parse {
                line: tok.span.line,
                col: tok.span.col,
                message: format!("expected integer timestamp, found {other:?}"),
            }),
        }
    }

    fn parse_inline_fact(&mut self) -> AbrialResult<FactAst> {
        let span = self.peek().span;
        let rel_name = self.parse_name(false)?;
        let (args, arg_roles) = self.parse_arg_list()?;
        Ok(FactAst {
            rel_name,
            args,
            arg_roles,
            meta: None,
            span,
        })
    }

    fn parse_cond_list_until_dot(&mut self) -> AbrialResult<Vec<CondAtomAst>> {
        let mut body = Vec::new();
        self.skip_newlines();
        while !matches!(self.peek().kind, TokenKind::Dot | TokenKind::Eof) {
            body.push(self.parse_cond_atom()?);
            self.skip_newlines();
            if matches!(self.peek().kind, TokenKind::Comma) {
                self.advance();
                self.skip_newlines();
            } else {
                break;
            }
        }
        self.expect(TokenKind::Dot, "'.' to terminate association clause")?;
        Ok(body)
    }

    fn parse_cond_atom(&mut self) -> AbrialResult<CondAtomAst> {
        let span = self.peek().span;
        let quantifier = match self.peek().kind {
            TokenKind::Tilde => {
                self.advance();
                Quantifier::Neg
            }
            TokenKind::Caret => {
                self.advance();
                Quantifier::Once
            }
            TokenKind::At => {
                self.advance();
                Quantifier::Rep
            }
            _ => Quantifier::None,
        };
        let rel_name = self.parse_name(false)?;
        let (args, arg_roles) = self.parse_arg_list()?;
        Ok(CondAtomAst {
            quantifier,
            rel_name,
            args,
            arg_roles,
            span,
        })
    }

    fn parse_arg_list(&mut self) -> AbrialResult<(Vec<TermAst>, Vec<Option<String>>)> {
        self.expect(TokenKind::LParen, "'(' for argument list")?;
        let mut args = Vec::new();
        let mut roles = Vec::new();
        self.skip_newlines();
        if !matches!(self.peek().kind, TokenKind::RParen) {
            loop {
                self.skip_newlines();
                let mut role: Option<String> = None;
                if matches!(self.peek().kind, TokenKind::Word(_)) {
                    let saved = self.pos;
                    if let Ok(candidate) = self.parse_name(true) {
                        if matches!(self.peek().kind, TokenKind::Eq) {
                            self.advance();
                            self.skip_newlines();
                            role = Some(candidate);
                        } else {
                            self.pos = saved;
                        }
                    } else {
                        self.pos = saved;
                    }
                }
                args.push(self.parse_term()?);
                roles.push(role);
                self.skip_newlines();
                if matches!(self.peek().kind, TokenKind::Comma) {
                    self.advance();
                } else {
                    break;
                }
            }
        }
        self.expect(TokenKind::RParen, "')' to close argument list")?;
        if roles.iter().all(Option::is_none) {
            roles.clear();
        }
        Ok((args, roles))
    }

    fn parse_term(&mut self) -> AbrialResult<TermAst> {
        match &self.peek().kind {
            TokenKind::Str(_) => {
                if let TokenKind::Str(s) = self.advance().kind {
                    Ok(TermAst::Str(s))
                } else {
                    unreachable!()
                }
            }
            TokenKind::StructId(_) => {
                if let TokenKind::StructId(id) = self.advance().kind {
                    let class_qualifier = if matches!(self.peek().kind, TokenKind::Colon) {
                        self.advance();
                        Some(self.parse_name(true)?)
                    } else {
                        None
                    };
                    Ok(TermAst::StructId {
                        id,
                        class_qualifier,
                    })
                } else {
                    unreachable!()
                }
            }
            TokenKind::Int(n) => {
                // Check if this integer starts a path (`22\A`) or qualified object (`22:House`).
                if matches!(
                    self.peek_at(1).kind,
                    TokenKind::Backslash | TokenKind::Colon
                ) {
                    let path = self.parse_path(true)?;
                    let class_qualifier = if matches!(self.peek().kind, TokenKind::Colon) {
                        self.advance();
                        Some(self.parse_name(true)?)
                    } else {
                        None
                    };
                    Ok(TermAst::Ident {
                        path,
                        class_qualifier,
                    })
                } else {
                    let val = *n;
                    self.advance();
                    Ok(TermAst::Int(val))
                }
            }
            TokenKind::Num(v) => {
                let val = *v;
                self.advance();
                Ok(TermAst::Num(val))
            }
            TokenKind::Word(_) => {
                let path = self.parse_path(true)?;
                let class_qualifier = if matches!(self.peek().kind, TokenKind::Colon) {
                    self.advance();
                    Some(self.parse_name(true)?)
                } else {
                    None
                };
                Ok(TermAst::Ident {
                    path,
                    class_qualifier,
                })
            }
            other => Err(AbrialError::Parse {
                line: self.peek().span.line,
                col: self.peek().span.col,
                message: format!("expected term, found {other:?}"),
            }),
        }
    }

    fn parse_path(&mut self, allow_spaces: bool) -> AbrialResult<Vec<String>> {
        let mut segments = vec![self.parse_name(allow_spaces)?];
        while matches!(self.peek().kind, TokenKind::Backslash) {
            self.advance();
            segments.push(self.parse_name(allow_spaces)?);
        }
        Ok(segments)
    }

    /// Parses an Abrial aspect name inside `LINK(...)` that may span line breaks (`ddl.htm:577-578`).
    fn parse_multiline_name(&mut self) -> AbrialResult<String> {
        let mut out = self.parse_name(true)?;
        loop {
            let saved = self.pos;
            if matches!(self.peek().kind, TokenKind::Newline) {
                self.skip_newlines();
                if matches!(self.peek().kind, TokenKind::Word(_) | TokenKind::Int(_)) {
                    let cont = self.parse_name(true)?;
                    out.push(' ');
                    out.push_str(&cont);
                    continue;
                }
                self.pos = saved;
            }
            break;
        }
        Ok(out)
    }

    /// Parses an Abrial identifier that may contain contiguous dots (like `W.`) and,
    /// where syntactically unambiguous, internal spaces (like `Part of speach` or `relate to`).
    fn parse_name(&mut self, allow_spaces: bool) -> AbrialResult<String> {
        let tok = self.peek().clone();
        let mut out = match tok.kind {
            TokenKind::Word(w) => {
                self.advance();
                w
            }
            TokenKind::Int(n) => {
                self.advance();
                n.to_string()
            }
            _ => {
                return Err(AbrialError::Parse {
                    line: tok.span.line,
                    col: tok.span.col,
                    message: format!("expected identifier, found {:?}", tok.kind),
                });
            }
        };

        loop {
            let next = self.peek();
            match &next.kind {
                // Contiguous dot inside identifier (e.g., `W.` in `ISA(W.,W)`)
                TokenKind::Dot if !next.leading_space => {
                    self.advance();
                    out.push('.');
                }
                TokenKind::Word(w) if !next.leading_space => {
                    let s = w.clone();
                    self.advance();
                    out.push_str(&s);
                }
                TokenKind::Int(n) if !next.leading_space => {
                    let s = n.to_string();
                    self.advance();
                    out.push_str(&s);
                }
                TokenKind::Word(w) if allow_spaces && next.leading_space => {
                    let s = w.clone();
                    self.advance();
                    out.push(' ');
                    out.push_str(&s);
                }
                TokenKind::Int(n) if allow_spaces && next.leading_space => {
                    let s = n.to_string();
                    self.advance();
                    out.push(' ');
                    out.push_str(&s);
                }
                _ => break,
            }
        }
        Ok(out)
    }
}

fn single_segment(path: &[String], span: Span, what: &str) -> AbrialResult<String> {
    if path.len() == 1 {
        Ok(path[0].clone())
    } else {
        Err(AbrialError::Parse {
            line: span.line,
            col: span.col,
            message: format!(
                "{what} name cannot be a compound path '{}'",
                path.join("\\")
            ),
        })
    }
}
