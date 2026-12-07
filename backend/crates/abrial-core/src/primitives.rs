use crate::error::{AbrialError, AbrialResult};
use crate::ids::{ObjectId, Value};
use crate::storage::Network;
use std::cmp::Ordering;

/// Built-in Abrial primitive operations (19 core 2006 primitives + v3.0 `MOD`, `STRLEN`, `NAME`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrimitiveOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Cat,
    Int,
    Num,
    Str,
    ToInt,
    ToNum,
    ToStr,
    StrLen,
    Name,
    Eq,
    Ne,
    Gt,
    Ge,
    Lt,
    Le,
    Let,
    Set,
    /// Neuro-symbolic 3-ary cosine similarity primitive `COSINE(A, B, Sim)` (Stage 9D, disabled in `strict_v16`).
    Cosine,
    /// Pilot Stage 0: 1-ary `ACTOR(X)` binds `X` to the authenticated caller's actor name (or compares a
    /// bound `X` with it); fails when no actor is set. Only valid inside `RULE` bodies; disabled in `strict_v16`.
    Actor,
}

impl PrimitiveOp {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "ADD" => Some(Self::Add),
            "SUB" => Some(Self::Sub),
            "MUL" => Some(Self::Mul),
            "DIV" => Some(Self::Div),
            "MOD" => Some(Self::Mod),
            "CAT" => Some(Self::Cat),
            "INT" => Some(Self::Int),
            "NUM" => Some(Self::Num),
            "STR" => Some(Self::Str),
            "TOINT" => Some(Self::ToInt),
            "TONUM" => Some(Self::ToNum),
            "TOSTR" => Some(Self::ToStr),
            "STRLEN" => Some(Self::StrLen),
            "NAME" => Some(Self::Name),
            "EQ" => Some(Self::Eq),
            "NE" => Some(Self::Ne),
            "GT" => Some(Self::Gt),
            "GE" => Some(Self::Ge),
            "LT" => Some(Self::Lt),
            "LE" => Some(Self::Le),
            "LET" => Some(Self::Let),
            "SET" => Some(Self::Set),
            "COSINE" => Some(Self::Cosine),
            "ACTOR" => Some(Self::Actor),
            _ => None,
        }
    }

    /// Resolves a built-in primitive respecting arity disambiguation:
    /// `NAME` is the 2-ary display-name primitive only when called with 2 arguments,
    /// preserving the 3-ary Nucleo `REAL` relation `NAME(ITEMS, NAME_OF, CLASS)` (`nucleo.htm:885`).
    pub fn resolve_for_call(name: &str, arity: usize) -> Option<Self> {
        Self::resolve_for_call_with_config(name, arity, false)
    }

    /// Resolves a built-in primitive respecting both arity disambiguation and `strict_v16` mode
    /// (in strict v1.6 mode, v3.0/v3.5 primitives `MOD`, `STRLEN`, 2-ary `NAME`, and `COSINE` are disabled).
    pub fn resolve_for_call_with_config(
        name: &str,
        arity: usize,
        strict_v16: bool,
    ) -> Option<Self> {
        let op = Self::from_name(name)?;
        if strict_v16 && matches!(op, Self::Mod | Self::StrLen | Self::Name | Self::Cosine) {
            return None;
        }
        if op == Self::Name && arity != 2 {
            return None;
        }
        if op == Self::Cosine && arity != 3 {
            return None;
        }
        // Pilot Stage 0: `ACTOR` is an extension beyond the 2006 primitive set (strict v1.6 keeps it off).
        // A wrong arity is reported as `ArityMismatch` at evaluation time instead of silently turning
        // `ACTOR(...)` into an implicit Event relation.
        if op == Self::Actor && strict_v16 {
            return None;
        }
        Some(op)
    }

    pub fn is_constructor_or_converter(self) -> bool {
        matches!(
            self,
            Self::Int
                | Self::Num
                | Self::Str
                | Self::ToInt
                | Self::ToNum
                | Self::ToStr
                | Self::StrLen
        )
    }

    pub fn is_mutating_arith_or_cat(self) -> bool {
        matches!(
            self,
            Self::Add | Self::Sub | Self::Mul | Self::Div | Self::Mod | Self::Cat
        )
    }

    pub fn is_comparison(self) -> bool {
        matches!(
            self,
            Self::Eq | Self::Ne | Self::Gt | Self::Ge | Self::Lt | Self::Le
        )
    }
}

fn finite_num(v: f64) -> Option<Value> {
    if v.is_finite() {
        Some(Value::num(v))
    } else {
        None
    }
}

/// Evaluates numeric/string binary operation `op(lhs, rhs)` returning the updated `Value`.
pub fn apply_mutating_op(op: PrimitiveOp, lhs: &Value, rhs: &Value) -> AbrialResult<Option<Value>> {
    match op {
        PrimitiveOp::Add => match (lhs, rhs) {
            (Value::Int(a), Value::Int(b)) => Ok(a.checked_add(*b).map(Value::Int)),
            (Value::Num(a), Value::Num(b)) => Ok(finite_num(a + b)),
            (Value::Num(a), Value::Int(b)) => Ok(finite_num(a + *b as f64)),
            (Value::Int(a), Value::Num(b)) => Ok(finite_num(*a as f64 + b)),
            _ => Ok(None),
        },
        PrimitiveOp::Sub => match (lhs, rhs) {
            (Value::Int(a), Value::Int(b)) => Ok(a.checked_sub(*b).map(Value::Int)),
            (Value::Num(a), Value::Num(b)) => Ok(finite_num(a - b)),
            (Value::Num(a), Value::Int(b)) => Ok(finite_num(a - *b as f64)),
            (Value::Int(a), Value::Num(b)) => Ok(finite_num(*a as f64 - b)),
            _ => Ok(None),
        },
        PrimitiveOp::Mul => match (lhs, rhs) {
            (Value::Int(a), Value::Int(b)) => Ok(a.checked_mul(*b).map(Value::Int)),
            (Value::Num(a), Value::Num(b)) => Ok(finite_num(a * b)),
            (Value::Num(a), Value::Int(b)) => Ok(finite_num(a * *b as f64)),
            (Value::Int(a), Value::Num(b)) => Ok(finite_num(*a as f64 * b)),
            _ => Ok(None),
        },
        PrimitiveOp::Div => match (lhs, rhs) {
            (Value::Int(_), Value::Int(0)) => Ok(None),
            (Value::Int(a), Value::Int(b)) => Ok(a.checked_div(*b).map(Value::Int)),
            (Value::Num(a), Value::Num(b)) if *b != 0.0 => Ok(finite_num(a / b)),
            (Value::Num(a), Value::Int(b)) if *b != 0 => Ok(finite_num(a / *b as f64)),
            (Value::Int(a), Value::Num(b)) if *b != 0.0 => Ok(finite_num(*a as f64 / b)),
            _ => Ok(None),
        },
        PrimitiveOp::Mod => match (lhs, rhs) {
            (Value::Int(_), Value::Int(0)) => Ok(None),
            (Value::Int(a), Value::Int(b)) => Ok(a.checked_rem(*b).map(Value::Int)),
            (Value::Num(a), Value::Num(b)) if *b != 0.0 => Ok(finite_num(a % b)),
            (Value::Num(a), Value::Int(b)) if *b != 0 => Ok(finite_num(a % *b as f64)),
            (Value::Int(a), Value::Num(b)) if *b != 0.0 => Ok(finite_num((*a as f64) % b)),
            _ => Ok(None),
        },
        PrimitiveOp::Cat => match lhs {
            Value::Str(s) => Ok(Some(Value::Str(format!("{s}{}", rhs.to_abrial_string())))),
            _ => Ok(None),
        },
        _ => Err(AbrialError::Query(format!(
            "internal error: {op:?} is not a mutating arithmetic/string op"
        ))),
    }
}

/// Evaluates constructor / converter `INT`, `NUM`, `STR`, `TOINT`, `TONUM`, `TOSTR`, `STRLEN`.
pub fn apply_construct_or_convert(op: PrimitiveOp, src: &Value) -> Option<Value> {
    match op {
        PrimitiveOp::Int | PrimitiveOp::ToInt => src.as_i64().map(Value::Int),
        PrimitiveOp::Num | PrimitiveOp::ToNum => src.as_f64().and_then(finite_num),
        PrimitiveOp::Str | PrimitiveOp::ToStr => Some(Value::Str(src.to_abrial_string())),
        PrimitiveOp::StrLen => Some(Value::Int(src.to_abrial_string().chars().count() as i64)),
        _ => None,
    }
}

/// Checks `LET` type compatibility (`vr.htm:418-429`): `INT` accepts `INT`, `NUM` accepts `NUM`/`INT`, `STR` accepts `STR`.
pub fn coerce_for_let(target_current: &Value, rhs: &Value) -> Option<Value> {
    match (target_current, rhs) {
        (Value::Int(_), Value::Int(b)) => Some(Value::Int(*b)),
        (Value::Num(_), Value::Num(b)) => Some(Value::num(*b)),
        (Value::Num(_), Value::Int(b)) => Some(Value::num(*b as f64)),
        (Value::Str(_), Value::Str(b)) => Some(Value::Str(b.clone())),
        _ => None,
    }
}

/// Semantic equality between two `Value`s (with numeric equality `Int(5) == Num(5.0)`).
pub fn values_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Num(x), Value::Num(y)) => x == y,
        (Value::Int(x), Value::Num(y)) => (*x as f64) == *y,
        (Value::Num(x), Value::Int(y)) => *x == (*y as f64),
        (Value::Str(x), Value::Str(y)) => x == y,
        _ => false,
    }
}

/// Ordering comparison between two `Value`s (`GT`, `GE`, `LT`, `LE`).
pub fn compare_values(a: &Value, b: &Value) -> Option<Ordering> {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => Some(x.cmp(y)),
        (Value::Num(x), Value::Num(y)) => x.partial_cmp(y),
        (Value::Int(x), Value::Num(y)) => (*x as f64).partial_cmp(y),
        (Value::Num(x), Value::Int(y)) => x.partial_cmp(&(*y as f64)),
        (Value::Str(x), Value::Str(y)) => Some(x.cmp(y)),
        _ => None,
    }
}

/// Evaluates `EQ`/`NE`/`GT`/`GE`/`LT`/`LE` across either `ObjectId`s or scalar `Value`s.
pub fn eval_comparison(
    net: &Network,
    op: PrimitiveOp,
    a_obj: Option<ObjectId>,
    a_val: Option<&Value>,
    b_obj: Option<ObjectId>,
    b_val: Option<&Value>,
) -> bool {
    let va = a_val.or_else(|| a_obj.and_then(|id| net.object(id).and_then(|o| o.value.as_ref())));
    let vb = b_val.or_else(|| b_obj.and_then(|id| net.object(id).and_then(|o| o.value.as_ref())));
    let a_bound = a_obj.is_some() || a_val.is_some();
    let b_bound = b_obj.is_some() || b_val.is_some();

    let ord = match (va, vb) {
        (Some(x), Some(y)) => compare_values(x, y),
        (None, None) => a_obj
            .zip(b_obj)
            .map(|(ao, bo)| net.display_object(ao).cmp(&net.display_object(bo))),
        _ => None,
    };

    match op {
        PrimitiveOp::Eq => match (va, vb) {
            (Some(x), Some(y)) => values_equal(x, y),
            (None, None) => a_obj.is_some() && a_obj == b_obj,
            _ => false,
        },
        PrimitiveOp::Ne => {
            if !a_bound || !b_bound {
                return false;
            }
            !eval_comparison(net, PrimitiveOp::Eq, a_obj, a_val, b_obj, b_val)
        }
        PrimitiveOp::Gt => matches!(ord, Some(Ordering::Greater)),
        PrimitiveOp::Ge => matches!(ord, Some(Ordering::Greater | Ordering::Equal)),
        PrimitiveOp::Lt => matches!(ord, Some(Ordering::Less)),
        PrimitiveOp::Le => matches!(ord, Some(Ordering::Less | Ordering::Equal)),
        _ => false,
    }
}
