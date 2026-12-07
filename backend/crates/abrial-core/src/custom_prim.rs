//! DB-stored `CUSTOM_PRIMITIVE` plugins (`Dir 8` / `B-8`) with a zero-dependency,
//! deterministic, side-effect-free expression sandbox callable from queries, `VR` clauses,
//! and `RULE` LHS/RHS.

use crate::error::{AbrialError, AbrialResult};
use crate::ids::Value;
use std::collections::HashMap;

pub const MAX_EXPR_STEPS: usize = 4_096;
pub const MAX_EXPR_DEPTH: usize = 64;

/// Named typed parameter in a `Name:PRIMITIVE(...)` declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrimParamSpec {
    pub name: String,
    pub domain_name: String,
}

/// Declarative custom primitive stored inside the Abrial database (`Network`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomPrimitiveDef {
    pub name: String,
    pub inputs: Vec<PrimParamSpec>,
    pub output: PrimParamSpec,
    /// When `true` and the expression evaluates to a `List`, yields one solution row per list element.
    pub multi: bool,
    pub expr: String,
    pub doc: Option<String>,
    pub version: i64,
    pub author: Option<String>,
}

impl CustomPrimitiveDef {
    /// Total relational arity: `inputs.len() + 1` (last argument is the output slot).
    pub fn arity(&self) -> usize {
        self.inputs.len() + 1
    }

    /// Formats the primitive back into canonical `.AB` DDL syntax.
    pub fn format_ddl(&self) -> String {
        let ins: Vec<String> = self
            .inputs
            .iter()
            .map(|p| format!("{}:{}", p.name, p.domain_name))
            .collect();
        let mut parts = vec![
            format!("IN=({})", ins.join(", ")),
            format!("OUT={}:{}", self.output.name, self.output.domain_name),
        ];
        if self.multi {
            parts.push("MULTI=true".to_string());
        }
        parts.push(format!("EXPR={}", quote_ab_str(&self.expr)));
        if let Some(ref doc) = self.doc {
            parts.push(format!("DOC={}", quote_ab_str(doc)));
        }
        if self.version != 1 {
            parts.push(format!("VERSION={}", self.version));
        }
        if let Some(ref author) = self.author {
            parts.push(format!("AUTHOR={}", quote_ab_str(author)));
        }
        format!("{}:PRIMITIVE({})", self.name, parts.join(", "))
    }
}

fn quote_ab_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Validates expression syntax and ensures all referenced variables exist in `def.inputs`.
pub fn validate_custom_primitive(def: &CustomPrimitiveDef) -> AbrialResult<()> {
    if def.name.trim().is_empty() {
        return Err(AbrialError::Schema(
            "PRIMITIVE name cannot be empty".to_string(),
        ));
    }
    if def.inputs.is_empty() {
        return Err(AbrialError::Schema(format!(
            "PRIMITIVE '{}' must declare at least one IN parameter",
            def.name
        )));
    }
    if def.expr.trim().is_empty() {
        return Err(AbrialError::Schema(format!(
            "PRIMITIVE '{}' must declare a non-empty EXPR",
            def.name
        )));
    }
    let expr = parse_expr(&def.expr)?;
    let input_names: Vec<&str> = def.inputs.iter().map(|p| p.name.as_str()).collect();
    validate_expr_vars(&expr, &input_names, &def.name)
}

/// Evaluates `def` on positional `input_vals`, returning 0..N output `Value`s.
pub fn eval_custom_primitive(
    def: &CustomPrimitiveDef,
    input_vals: &[Value],
) -> AbrialResult<Vec<Value>> {
    if input_vals.len() != def.inputs.len() {
        return Err(AbrialError::ArityMismatch {
            relation: def.name.clone(),
            expected: def.inputs.len(),
            actual: input_vals.len(),
        });
    }
    let expr = parse_expr(&def.expr)?;
    let mut vars = HashMap::with_capacity(def.inputs.len());
    for (spec, val) in def.inputs.iter().zip(input_vals.iter()) {
        vars.insert(spec.name.clone(), ExprVal::from_value(val));
    }
    let mut ctx = EvalCtx { vars, steps: 0 };
    let res = ctx.eval(&expr, 0)?;

    if def.multi {
        match res {
            ExprVal::List(items) => {
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    out.push(item.into_value(&def.output.domain_name));
                }
                Ok(out)
            }
            single => Ok(vec![single.into_value(&def.output.domain_name)]),
        }
    } else {
        Ok(vec![res.into_value(&def.output.domain_name)])
    }
}

// =============================================================================
// Expression AST & Lexer
// =============================================================================

#[derive(Debug, Clone, PartialEq)]
enum ExprVal {
    Int(i64),
    Float(f64),
    Str(String),
    Bool(bool),
    List(Vec<ExprVal>),
}

impl ExprVal {
    fn from_value(v: &Value) -> Self {
        match v {
            Value::Int(i) => ExprVal::Int(*i),
            Value::Num(n) => ExprVal::Float(*n),
            Value::Str(s) => ExprVal::Str(s.clone()),
        }
    }

    fn as_f64(&self) -> Option<f64> {
        match self {
            ExprVal::Int(i) => Some(*i as f64),
            ExprVal::Float(f) => Some(*f),
            ExprVal::Str(s) => s.trim().parse::<f64>().ok(),
            ExprVal::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            ExprVal::List(_) => None,
        }
    }

    fn as_i64(&self) -> Option<i64> {
        match self {
            ExprVal::Int(i) => Some(*i),
            ExprVal::Float(f) if f.is_finite() => Some(f.trunc() as i64),
            ExprVal::Float(_) => None,
            ExprVal::Str(s) => s.trim().parse::<i64>().ok(),
            ExprVal::Bool(b) => Some(if *b { 1 } else { 0 }),
            ExprVal::List(_) => None,
        }
    }

    fn as_bool(&self) -> bool {
        match self {
            ExprVal::Bool(b) => *b,
            ExprVal::Int(i) => *i != 0,
            ExprVal::Float(f) => *f != 0.0 && !f.is_nan(),
            ExprVal::Str(s) => !s.is_empty(),
            ExprVal::List(l) => !l.is_empty(),
        }
    }

    fn to_plain_string(&self) -> String {
        match self {
            ExprVal::Int(i) => i.to_string(),
            ExprVal::Float(f) => {
                if f.fract() == 0.0 && f.abs() < 1e15 {
                    format!("{}", *f as i64)
                } else {
                    f.to_string()
                }
            }
            ExprVal::Str(s) => s.clone(),
            ExprVal::Bool(b) => if *b { "true" } else { "false" }.to_string(),
            ExprVal::List(items) => items
                .iter()
                .map(ExprVal::to_plain_string)
                .collect::<Vec<_>>()
                .join(","),
        }
    }

    fn into_value(self, target_domain: &str) -> Value {
        match target_domain {
            "INT" => match self {
                ExprVal::Int(i) => Value::Int(i),
                ExprVal::Float(f) if f.is_finite() => Value::Int(f.round() as i64),
                ExprVal::Bool(b) => Value::Int(if b { 1 } else { 0 }),
                ExprVal::Str(ref s) => s
                    .trim()
                    .parse::<i64>()
                    .map(Value::Int)
                    .unwrap_or_else(|_| Value::Str(s.clone())),
                other => Value::Str(other.to_plain_string()),
            },
            "NUM" => match self {
                ExprVal::Float(f) => Value::num(f),
                ExprVal::Int(i) => Value::num(i as f64),
                ExprVal::Bool(b) => Value::num(if b { 1.0 } else { 0.0 }),
                ExprVal::Str(ref s) => s
                    .trim()
                    .parse::<f64>()
                    .map(Value::num)
                    .unwrap_or_else(|_| Value::Str(s.clone())),
                other => Value::Str(other.to_plain_string()),
            },
            "STR" => Value::Str(self.to_plain_string()),
            _ => match self {
                ExprVal::Int(i) => Value::Int(i),
                ExprVal::Float(f) => Value::num(f),
                ExprVal::Str(s) => Value::Str(s),
                ExprVal::Bool(b) => Value::Int(if b { 1 } else { 0 }),
                ExprVal::List(_) => Value::Str(self.to_plain_string()),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Int(i64),
    Float(f64),
    Str(String),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    EqEq,
    BangEq,
    Lt,
    Le,
    Gt,
    Ge,
    AndAnd,
    OrOr,
    Bang,
    LParen,
    RParen,
    LBracket,
    RBracket,
    Comma,
    Eof,
}

fn lex_expr(src: &str) -> AbrialResult<Vec<Tok>> {
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut toks = Vec::new();
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        match c {
            '+' => {
                toks.push(Tok::Plus);
                i += 1;
            }
            '-' => {
                toks.push(Tok::Minus);
                i += 1;
            }
            '*' => {
                toks.push(Tok::Star);
                i += 1;
            }
            '/' => {
                toks.push(Tok::Slash);
                i += 1;
            }
            '%' => {
                toks.push(Tok::Percent);
                i += 1;
            }
            '(' => {
                toks.push(Tok::LParen);
                i += 1;
            }
            ')' => {
                toks.push(Tok::RParen);
                i += 1;
            }
            '[' => {
                toks.push(Tok::LBracket);
                i += 1;
            }
            ']' => {
                toks.push(Tok::RBracket);
                i += 1;
            }
            ',' => {
                toks.push(Tok::Comma);
                i += 1;
            }
            '=' if chars.get(i + 1) == Some(&'=') => {
                toks.push(Tok::EqEq);
                i += 2;
            }
            '!' if chars.get(i + 1) == Some(&'=') => {
                toks.push(Tok::BangEq);
                i += 2;
            }
            '!' => {
                toks.push(Tok::Bang);
                i += 1;
            }
            '<' if chars.get(i + 1) == Some(&'=') => {
                toks.push(Tok::Le);
                i += 2;
            }
            '<' => {
                toks.push(Tok::Lt);
                i += 1;
            }
            '>' if chars.get(i + 1) == Some(&'=') => {
                toks.push(Tok::Ge);
                i += 2;
            }
            '>' => {
                toks.push(Tok::Gt);
                i += 1;
            }
            '&' if chars.get(i + 1) == Some(&'&') => {
                toks.push(Tok::AndAnd);
                i += 2;
            }
            '|' if chars.get(i + 1) == Some(&'|') => {
                toks.push(Tok::OrOr);
                i += 2;
            }
            '\'' | '"' => {
                let quote = c;
                i += 1;
                let mut s = String::new();
                let mut closed = false;
                while i < chars.len() {
                    let ch = chars[i];
                    if ch == '\\' && i + 1 < chars.len() {
                        i += 1;
                        match chars[i] {
                            'n' => s.push('\n'),
                            'r' => s.push('\r'),
                            't' => s.push('\t'),
                            '\\' => s.push('\\'),
                            '\'' => s.push('\''),
                            '"' => s.push('"'),
                            other => s.push(other),
                        }
                        i += 1;
                    } else if ch == quote {
                        closed = true;
                        i += 1;
                        break;
                    } else {
                        s.push(ch);
                        i += 1;
                    }
                }
                if !closed {
                    return Err(AbrialError::Parse {
                        line: 1,
                        col: i,
                        message: "unterminated string literal in PRIMITIVE EXPR".to_string(),
                    });
                }
                toks.push(Tok::Str(s));
            }
            c if c.is_ascii_digit() => {
                let start = i;
                let mut is_float = false;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
                if i < chars.len()
                    && chars[i] == '.'
                    && chars.get(i + 1).is_some_and(|d| d.is_ascii_digit())
                {
                    is_float = true;
                    i += 1;
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                let raw: String = chars[start..i].iter().collect();
                if is_float {
                    let f = raw.parse::<f64>().map_err(|e| AbrialError::Parse {
                        line: 1,
                        col: start + 1,
                        message: format!("invalid float '{raw}': {e}"),
                    })?;
                    toks.push(Tok::Float(f));
                } else {
                    let n = raw.parse::<i64>().map_err(|e| AbrialError::Parse {
                        line: 1,
                        col: start + 1,
                        message: format!("invalid integer '{raw}': {e}"),
                    })?;
                    toks.push(Tok::Int(n));
                }
            }
            c if c.is_alphabetic() || c == '_' => {
                let start = i;
                while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                let ident: String = chars[start..i].iter().collect();
                toks.push(Tok::Ident(ident));
            }
            other => {
                return Err(AbrialError::Parse {
                    line: 1,
                    col: i + 1,
                    message: format!("unexpected character '{other}' in PRIMITIVE EXPR"),
                });
            }
        }
    }
    toks.push(Tok::Eof);
    Ok(toks)
}

#[derive(Debug, Clone)]
enum Expr {
    Lit(ExprVal),
    Var(String),
    Unary {
        op: UnaryOp,
        inner: Box<Expr>,
    },
    Binary {
        op: BinOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Call {
        func: String,
        args: Vec<Expr>,
    },
    List(Vec<Expr>),
}

#[derive(Debug, Clone, Copy)]
enum UnaryOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, Copy)]
enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

struct ExprParser {
    toks: Vec<Tok>,
    pos: usize,
}

impl ExprParser {
    fn peek(&self) -> &Tok {
        self.toks.get(self.pos).unwrap_or(&Tok::Eof)
    }

    fn advance(&mut self) -> Tok {
        let t = self.peek().clone();
        if self.pos < self.toks.len() {
            self.pos += 1;
        }
        t
    }

    fn parse_or(&mut self, depth: usize) -> AbrialResult<Expr> {
        if depth > MAX_EXPR_DEPTH {
            return Err(AbrialError::Parse {
                line: 1,
                col: self.pos,
                message: "PRIMITIVE EXPR nesting exceeds limit".to_string(),
            });
        }
        let mut lhs = self.parse_and(depth + 1)?;
        while matches!(self.peek(), Tok::OrOr) {
            self.advance();
            let rhs = self.parse_and(depth + 1)?;
            lhs = Expr::Binary {
                op: BinOp::Or,
                left: Box::new(lhs),
                right: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_and(&mut self, depth: usize) -> AbrialResult<Expr> {
        let mut lhs = self.parse_eq(depth + 1)?;
        while matches!(self.peek(), Tok::AndAnd) {
            self.advance();
            let rhs = self.parse_eq(depth + 1)?;
            lhs = Expr::Binary {
                op: BinOp::And,
                left: Box::new(lhs),
                right: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_eq(&mut self, depth: usize) -> AbrialResult<Expr> {
        let mut lhs = self.parse_cmp(depth + 1)?;
        loop {
            let op = match self.peek() {
                Tok::EqEq => BinOp::Eq,
                Tok::BangEq => BinOp::Ne,
                _ => break,
            };
            self.advance();
            let rhs = self.parse_cmp(depth + 1)?;
            lhs = Expr::Binary {
                op,
                left: Box::new(lhs),
                right: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_cmp(&mut self, depth: usize) -> AbrialResult<Expr> {
        let mut lhs = self.parse_add(depth + 1)?;
        loop {
            let op = match self.peek() {
                Tok::Lt => BinOp::Lt,
                Tok::Le => BinOp::Le,
                Tok::Gt => BinOp::Gt,
                Tok::Ge => BinOp::Ge,
                _ => break,
            };
            self.advance();
            let rhs = self.parse_add(depth + 1)?;
            lhs = Expr::Binary {
                op,
                left: Box::new(lhs),
                right: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_add(&mut self, depth: usize) -> AbrialResult<Expr> {
        let mut lhs = self.parse_mul(depth + 1)?;
        loop {
            let op = match self.peek() {
                Tok::Plus => BinOp::Add,
                Tok::Minus => BinOp::Sub,
                _ => break,
            };
            self.advance();
            let rhs = self.parse_mul(depth + 1)?;
            lhs = Expr::Binary {
                op,
                left: Box::new(lhs),
                right: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self, depth: usize) -> AbrialResult<Expr> {
        let mut lhs = self.parse_unary(depth + 1)?;
        loop {
            let op = match self.peek() {
                Tok::Star => BinOp::Mul,
                Tok::Slash => BinOp::Div,
                Tok::Percent => BinOp::Rem,
                _ => break,
            };
            self.advance();
            let rhs = self.parse_unary(depth + 1)?;
            lhs = Expr::Binary {
                op,
                left: Box::new(lhs),
                right: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self, depth: usize) -> AbrialResult<Expr> {
        match self.peek() {
            Tok::Minus => {
                self.advance();
                let inner = self.parse_unary(depth + 1)?;
                Ok(Expr::Unary {
                    op: UnaryOp::Neg,
                    inner: Box::new(inner),
                })
            }
            Tok::Bang => {
                self.advance();
                let inner = self.parse_unary(depth + 1)?;
                Ok(Expr::Unary {
                    op: UnaryOp::Not,
                    inner: Box::new(inner),
                })
            }
            _ => self.parse_primary(depth + 1),
        }
    }

    fn parse_primary(&mut self, depth: usize) -> AbrialResult<Expr> {
        match self.advance() {
            Tok::Int(i) => Ok(Expr::Lit(ExprVal::Int(i))),
            Tok::Float(f) => Ok(Expr::Lit(ExprVal::Float(f))),
            Tok::Str(s) => Ok(Expr::Lit(ExprVal::Str(s))),
            Tok::Ident(name) => {
                if name == "true" {
                    return Ok(Expr::Lit(ExprVal::Bool(true)));
                }
                if name == "false" {
                    return Ok(Expr::Lit(ExprVal::Bool(false)));
                }
                if matches!(self.peek(), Tok::LParen) {
                    self.advance();
                    let mut args = Vec::new();
                    if !matches!(self.peek(), Tok::RParen) {
                        loop {
                            args.push(self.parse_or(depth + 1)?);
                            if matches!(self.peek(), Tok::Comma) {
                                self.advance();
                            } else {
                                break;
                            }
                        }
                    }
                    if !matches!(self.advance(), Tok::RParen) {
                        return Err(AbrialError::Parse {
                            line: 1,
                            col: self.pos,
                            message: format!("expected ')' after call to '{name}'"),
                        });
                    }
                    Ok(Expr::Call { func: name, args })
                } else {
                    Ok(Expr::Var(name))
                }
            }
            Tok::LParen => {
                let inner = self.parse_or(depth + 1)?;
                if !matches!(self.advance(), Tok::RParen) {
                    return Err(AbrialError::Parse {
                        line: 1,
                        col: self.pos,
                        message: "expected closing ')' in PRIMITIVE EXPR".to_string(),
                    });
                }
                Ok(inner)
            }
            Tok::LBracket => {
                let mut items = Vec::new();
                if !matches!(self.peek(), Tok::RBracket) {
                    loop {
                        items.push(self.parse_or(depth + 1)?);
                        if matches!(self.peek(), Tok::Comma) {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                }
                if !matches!(self.advance(), Tok::RBracket) {
                    return Err(AbrialError::Parse {
                        line: 1,
                        col: self.pos,
                        message: "expected closing ']' in list literal".to_string(),
                    });
                }
                Ok(Expr::List(items))
            }
            other => Err(AbrialError::Parse {
                line: 1,
                col: self.pos,
                message: format!("unexpected token {other:?} in PRIMITIVE EXPR"),
            }),
        }
    }
}

fn parse_expr(src: &str) -> AbrialResult<Expr> {
    let toks = lex_expr(src)?;
    let mut parser = ExprParser { toks, pos: 0 };
    let expr = parser.parse_or(0)?;
    if !matches!(parser.peek(), Tok::Eof) {
        return Err(AbrialError::Parse {
            line: 1,
            col: parser.pos,
            message: format!(
                "unexpected trailing token {:?} in PRIMITIVE EXPR",
                parser.peek()
            ),
        });
    }
    Ok(expr)
}

fn validate_expr_vars(expr: &Expr, allowed_vars: &[&str], prim_name: &str) -> AbrialResult<()> {
    match expr {
        Expr::Lit(_) => Ok(()),
        Expr::Var(v) => {
            if allowed_vars.contains(&v.as_str()) {
                Ok(())
            } else {
                Err(AbrialError::Schema(format!(
                    "PRIMITIVE '{prim_name}' EXPR references undeclared input parameter '{v}'"
                )))
            }
        }
        Expr::Unary { inner, .. } => validate_expr_vars(inner, allowed_vars, prim_name),
        Expr::Binary { left, right, .. } => {
            validate_expr_vars(left, allowed_vars, prim_name)?;
            validate_expr_vars(right, allowed_vars, prim_name)
        }
        Expr::Call { func, args } => {
            if !is_known_builtin_func(func) {
                return Err(AbrialError::Schema(format!(
                    "PRIMITIVE '{prim_name}' EXPR calls unknown sandbox function '{func}'"
                )));
            }
            for a in args {
                validate_expr_vars(a, allowed_vars, prim_name)?;
            }
            Ok(())
        }
        Expr::List(items) => {
            for item in items {
                validate_expr_vars(item, allowed_vars, prim_name)?;
            }
            Ok(())
        }
    }
}

fn is_known_builtin_func(name: &str) -> bool {
    matches!(
        name,
        "if" | "abs"
            | "min"
            | "max"
            | "round"
            | "floor"
            | "ceil"
            | "clamp"
            | "sqrt"
            | "pow"
            | "int"
            | "float"
            | "str"
            | "len"
            | "upper"
            | "lower"
            | "trim"
            | "contains"
            | "starts_with"
            | "ends_with"
            | "replace"
            | "substr"
            | "split"
            | "join"
            | "count"
            | "first"
            | "last"
            | "at"
    )
}

// =============================================================================
// Sandboxed Expression Evaluator
// =============================================================================

struct EvalCtx {
    vars: HashMap<String, ExprVal>,
    steps: usize,
}

impl EvalCtx {
    fn tick(&mut self) -> AbrialResult<()> {
        self.steps += 1;
        if self.steps > MAX_EXPR_STEPS {
            return Err(AbrialError::StepLimitExceeded(MAX_EXPR_STEPS));
        }
        Ok(())
    }

    fn eval(&mut self, expr: &Expr, depth: usize) -> AbrialResult<ExprVal> {
        self.tick()?;
        if depth > MAX_EXPR_DEPTH {
            return Err(AbrialError::StepLimitExceeded(MAX_EXPR_DEPTH));
        }
        match expr {
            Expr::Lit(v) => Ok(v.clone()),
            Expr::Var(name) => self
                .vars
                .get(name)
                .cloned()
                .ok_or_else(|| AbrialError::Query(format!("unbound PRIMITIVE param '{name}'"))),
            Expr::List(items) => {
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    out.push(self.eval(item, depth + 1)?);
                }
                Ok(ExprVal::List(out))
            }
            Expr::Unary { op, inner } => {
                let v = self.eval(inner, depth + 1)?;
                match op {
                    UnaryOp::Neg => match v {
                        ExprVal::Int(i) => Ok(ExprVal::Int(i.saturating_neg())),
                        ExprVal::Float(f) => Ok(ExprVal::Float(-f)),
                        _ => Err(AbrialError::Query(
                            "unary '-' requires numeric operand".to_string(),
                        )),
                    },
                    UnaryOp::Not => Ok(ExprVal::Bool(!v.as_bool())),
                }
            }
            Expr::Binary { op, left, right } => {
                // Short-circuit logical operators.
                if matches!(op, BinOp::And) {
                    let l = self.eval(left, depth + 1)?;
                    if !l.as_bool() {
                        return Ok(ExprVal::Bool(false));
                    }
                    let r = self.eval(right, depth + 1)?;
                    return Ok(ExprVal::Bool(r.as_bool()));
                }
                if matches!(op, BinOp::Or) {
                    let l = self.eval(left, depth + 1)?;
                    if l.as_bool() {
                        return Ok(ExprVal::Bool(true));
                    }
                    let r = self.eval(right, depth + 1)?;
                    return Ok(ExprVal::Bool(r.as_bool()));
                }
                let l = self.eval(left, depth + 1)?;
                let r = self.eval(right, depth + 1)?;
                eval_binary(*op, l, r)
            }
            Expr::Call { func, args } => {
                if func == "if" {
                    if args.len() != 3 {
                        return Err(AbrialError::Query(
                            "if(cond, then, else) requires 3 arguments".to_string(),
                        ));
                    }
                    let cond = self.eval(&args[0], depth + 1)?;
                    return if cond.as_bool() {
                        self.eval(&args[1], depth + 1)
                    } else {
                        self.eval(&args[2], depth + 1)
                    };
                }
                let mut evaled = Vec::with_capacity(args.len());
                for a in args {
                    evaled.push(self.eval(a, depth + 1)?);
                }
                eval_func(func, &evaled)
            }
        }
    }
}

fn eval_binary(op: BinOp, l: ExprVal, r: ExprVal) -> AbrialResult<ExprVal> {
    match op {
        BinOp::Add => match (l, r) {
            (ExprVal::Int(a), ExprVal::Int(b)) => Ok(ExprVal::Int(a.saturating_add(b))),
            (ExprVal::Str(a), b) => Ok(ExprVal::Str(format!("{a}{}", b.to_plain_string()))),
            (a, ExprVal::Str(b)) => Ok(ExprVal::Str(format!("{}{b}", a.to_plain_string()))),
            (a, b) => {
                let fa = a.as_f64().ok_or_else(|| {
                    AbrialError::Query("'+' requires numeric or string operands".to_string())
                })?;
                let fb = b.as_f64().ok_or_else(|| {
                    AbrialError::Query("'+' requires numeric or string operands".to_string())
                })?;
                Ok(ExprVal::Float(fa + fb))
            }
        },
        BinOp::Sub => match (l, r) {
            (ExprVal::Int(a), ExprVal::Int(b)) => Ok(ExprVal::Int(a.saturating_sub(b))),
            (a, b) => Ok(ExprVal::Float(
                a.as_f64()
                    .ok_or_else(|| AbrialError::Query("'-' requires numbers".to_string()))?
                    - b.as_f64()
                        .ok_or_else(|| AbrialError::Query("'-' requires numbers".to_string()))?,
            )),
        },
        BinOp::Mul => match (l, r) {
            (ExprVal::Int(a), ExprVal::Int(b)) => Ok(ExprVal::Int(a.saturating_mul(b))),
            (a, b) => Ok(ExprVal::Float(
                a.as_f64()
                    .ok_or_else(|| AbrialError::Query("'*' requires numbers".to_string()))?
                    * b.as_f64()
                        .ok_or_else(|| AbrialError::Query("'*' requires numbers".to_string()))?,
            )),
        },
        BinOp::Div => {
            let fa = l
                .as_f64()
                .ok_or_else(|| AbrialError::Query("'/' requires numbers".to_string()))?;
            let fb = r
                .as_f64()
                .ok_or_else(|| AbrialError::Query("'/' requires numbers".to_string()))?;
            if fb == 0.0 {
                return Err(AbrialError::Query(
                    "division by zero in PRIMITIVE EXPR".to_string(),
                ));
            }
            if let (ExprVal::Int(a), ExprVal::Int(b)) = (l, r) {
                if a % b == 0 {
                    return Ok(ExprVal::Int(a / b));
                }
            }
            Ok(ExprVal::Float(fa / fb))
        }
        BinOp::Rem => match (l, r) {
            (ExprVal::Int(a), ExprVal::Int(b)) => {
                if b == 0 {
                    return Err(AbrialError::Query(
                        "modulo by zero in PRIMITIVE EXPR".to_string(),
                    ));
                }
                Ok(ExprVal::Int(a % b))
            }
            (a, b) => {
                let fa = a
                    .as_f64()
                    .ok_or_else(|| AbrialError::Query("'%' requires numbers".to_string()))?;
                let fb = b
                    .as_f64()
                    .ok_or_else(|| AbrialError::Query("'%' requires numbers".to_string()))?;
                if fb == 0.0 {
                    return Err(AbrialError::Query(
                        "modulo by zero in PRIMITIVE EXPR".to_string(),
                    ));
                }
                Ok(ExprVal::Float(fa % fb))
            }
        },
        BinOp::Eq => Ok(ExprVal::Bool(expr_vals_equal(&l, &r))),
        BinOp::Ne => Ok(ExprVal::Bool(!expr_vals_equal(&l, &r))),
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            let ord = compare_expr_vals(&l, &r);
            let res = match op {
                BinOp::Lt => ord.is_lt(),
                BinOp::Le => ord.is_le(),
                BinOp::Gt => ord.is_gt(),
                BinOp::Ge => ord.is_ge(),
                _ => false,
            };
            Ok(ExprVal::Bool(res))
        }
        BinOp::And | BinOp::Or => unreachable!(),
    }
}

fn expr_vals_equal(a: &ExprVal, b: &ExprVal) -> bool {
    match (a, b) {
        (ExprVal::Int(x), ExprVal::Int(y)) => x == y,
        (ExprVal::Int(x), ExprVal::Float(y)) => (*x as f64 - y).abs() < 1e-12,
        (ExprVal::Float(x), ExprVal::Int(y)) => (x - *y as f64).abs() < 1e-12,
        (ExprVal::Float(x), ExprVal::Float(y)) => (x - y).abs() < 1e-12,
        (ExprVal::Str(x), ExprVal::Str(y)) => x == y,
        (ExprVal::Bool(x), ExprVal::Bool(y)) => x == y,
        (ExprVal::List(x), ExprVal::List(y)) => {
            x.len() == y.len() && x.iter().zip(y.iter()).all(|(u, v)| expr_vals_equal(u, v))
        }
        _ => false,
    }
}

fn compare_expr_vals(a: &ExprVal, b: &ExprVal) -> std::cmp::Ordering {
    if let (Some(fa), Some(fb)) = (a.as_f64(), b.as_f64()) {
        if !matches!(a, ExprVal::Str(_)) && !matches!(b, ExprVal::Str(_)) {
            return fa.total_cmp(&fb);
        }
    }
    a.to_plain_string().cmp(&b.to_plain_string())
}

fn eval_func(func: &str, args: &[ExprVal]) -> AbrialResult<ExprVal> {
    let need = |n: usize| -> AbrialResult<()> {
        if args.len() != n {
            Err(AbrialError::Query(format!(
                "function '{func}' expects {n} argument(s), got {}",
                args.len()
            )))
        } else {
            Ok(())
        }
    };
    let num_at = |idx: usize| -> AbrialResult<f64> {
        args[idx].as_f64().ok_or_else(|| {
            AbrialError::Query(format!("function '{func}' arg {idx} must be numeric"))
        })
    };

    match func {
        "abs" => {
            need(1)?;
            match &args[0] {
                ExprVal::Int(i) => Ok(ExprVal::Int(i.saturating_abs())),
                _ => Ok(ExprVal::Float(num_at(0)?.abs())),
            }
        }
        "min" => {
            if args.is_empty() {
                return Err(AbrialError::Query(
                    "min() requires at least 1 argument".to_string(),
                ));
            }
            let mut best = args[0].clone();
            for a in &args[1..] {
                if compare_expr_vals(a, &best).is_lt() {
                    best = a.clone();
                }
            }
            Ok(best)
        }
        "max" => {
            if args.is_empty() {
                return Err(AbrialError::Query(
                    "max() requires at least 1 argument".to_string(),
                ));
            }
            let mut best = args[0].clone();
            for a in &args[1..] {
                if compare_expr_vals(a, &best).is_gt() {
                    best = a.clone();
                }
            }
            Ok(best)
        }
        "round" => {
            need(1)?;
            Ok(ExprVal::Int(num_at(0)?.round() as i64))
        }
        "floor" => {
            need(1)?;
            Ok(ExprVal::Int(num_at(0)?.floor() as i64))
        }
        "ceil" => {
            need(1)?;
            Ok(ExprVal::Int(num_at(0)?.ceil() as i64))
        }
        "clamp" => {
            need(3)?;
            let x = num_at(0)?;
            let lo = num_at(1)?;
            let hi = num_at(2)?;
            let clamped = x.max(lo).min(hi);
            if matches!(
                (&args[0], &args[1], &args[2]),
                (ExprVal::Int(_), ExprVal::Int(_), ExprVal::Int(_))
            ) {
                Ok(ExprVal::Int(clamped as i64))
            } else {
                Ok(ExprVal::Float(clamped))
            }
        }
        "sqrt" => {
            need(1)?;
            let x = num_at(0)?;
            if x < 0.0 {
                return Err(AbrialError::Query("sqrt() of negative number".to_string()));
            }
            Ok(ExprVal::Float(x.sqrt()))
        }
        "pow" => {
            need(2)?;
            Ok(ExprVal::Float(num_at(0)?.powf(num_at(1)?)))
        }
        "int" => {
            need(1)?;
            args[0]
                .as_i64()
                .map(ExprVal::Int)
                .ok_or_else(|| AbrialError::Query("int() cannot convert value".to_string()))
        }
        "float" => {
            need(1)?;
            Ok(ExprVal::Float(num_at(0)?))
        }
        "str" => {
            need(1)?;
            Ok(ExprVal::Str(args[0].to_plain_string()))
        }
        "len" | "count" => {
            need(1)?;
            match &args[0] {
                ExprVal::Str(s) => Ok(ExprVal::Int(s.chars().count() as i64)),
                ExprVal::List(l) => Ok(ExprVal::Int(l.len() as i64)),
                other => Ok(ExprVal::Int(other.to_plain_string().chars().count() as i64)),
            }
        }
        "upper" => {
            need(1)?;
            Ok(ExprVal::Str(args[0].to_plain_string().to_uppercase()))
        }
        "lower" => {
            need(1)?;
            Ok(ExprVal::Str(args[0].to_plain_string().to_lowercase()))
        }
        "trim" => {
            need(1)?;
            Ok(ExprVal::Str(args[0].to_plain_string().trim().to_string()))
        }
        "contains" => {
            need(2)?;
            match &args[0] {
                ExprVal::List(items) => Ok(ExprVal::Bool(
                    items.iter().any(|x| expr_vals_equal(x, &args[1])),
                )),
                other => Ok(ExprVal::Bool(
                    other.to_plain_string().contains(&args[1].to_plain_string()),
                )),
            }
        }
        "starts_with" => {
            need(2)?;
            Ok(ExprVal::Bool(
                args[0]
                    .to_plain_string()
                    .starts_with(&args[1].to_plain_string()),
            ))
        }
        "ends_with" => {
            need(2)?;
            Ok(ExprVal::Bool(
                args[0]
                    .to_plain_string()
                    .ends_with(&args[1].to_plain_string()),
            ))
        }
        "replace" => {
            need(3)?;
            Ok(ExprVal::Str(args[0].to_plain_string().replace(
                &args[1].to_plain_string(),
                &args[2].to_plain_string(),
            )))
        }
        "substr" => {
            if args.len() != 2 && args.len() != 3 {
                return Err(AbrialError::Query(
                    "substr(s, start[, len]) expects 2 or 3 arguments".to_string(),
                ));
            }
            let s = args[0].to_plain_string();
            let start = args[1].as_i64().unwrap_or(0).max(0) as usize;
            let chars: Vec<char> = s.chars().collect();
            let slice = if start >= chars.len() {
                String::new()
            } else if args.len() == 3 {
                let len = args[2].as_i64().unwrap_or(0).max(0) as usize;
                chars[start..(start + len).min(chars.len())]
                    .iter()
                    .collect()
            } else {
                chars[start..].iter().collect()
            };
            Ok(ExprVal::Str(slice))
        }
        "split" => {
            need(2)?;
            let s = args[0].to_plain_string();
            let sep = args[1].to_plain_string();
            let parts: Vec<ExprVal> = if sep.is_empty() {
                s.chars().map(|c| ExprVal::Str(c.to_string())).collect()
            } else {
                s.split(&sep)
                    .map(|p| ExprVal::Str(p.trim().to_string()))
                    .filter(|v| !matches!(v, ExprVal::Str(t) if t.is_empty()))
                    .collect()
            };
            Ok(ExprVal::List(parts))
        }
        "join" => {
            need(2)?;
            let sep = args[1].to_plain_string();
            match &args[0] {
                ExprVal::List(items) => Ok(ExprVal::Str(
                    items
                        .iter()
                        .map(ExprVal::to_plain_string)
                        .collect::<Vec<_>>()
                        .join(&sep),
                )),
                other => Ok(ExprVal::Str(other.to_plain_string())),
            }
        }
        "first" => {
            need(1)?;
            match &args[0] {
                ExprVal::List(items) => items
                    .first()
                    .cloned()
                    .ok_or_else(|| AbrialError::Query("first() on empty list".to_string())),
                other => Ok(other.clone()),
            }
        }
        "last" => {
            need(1)?;
            match &args[0] {
                ExprVal::List(items) => items
                    .last()
                    .cloned()
                    .ok_or_else(|| AbrialError::Query("last() on empty list".to_string())),
                other => Ok(other.clone()),
            }
        }
        "at" => {
            need(2)?;
            let idx = args[1].as_i64().unwrap_or(-1);
            match &args[0] {
                ExprVal::List(items) if idx >= 0 && (idx as usize) < items.len() => {
                    Ok(items[idx as usize].clone())
                }
                _ => Err(AbrialError::Query(format!(
                    "at() index {idx} out of bounds"
                ))),
            }
        }
        other => Err(AbrialError::Query(format!(
            "unknown PRIMITIVE sandbox function '{other}'"
        ))),
    }
}
