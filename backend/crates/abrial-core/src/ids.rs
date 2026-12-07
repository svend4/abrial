use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::num::NonZeroU64;

/// Unique identifier for every entity (user object, class, link, slot, rule, value) in the network.
/// Zero is reserved for "null / unset" in classic Abrial semantics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ObjectId(pub NonZeroU64);

impl ObjectId {
    pub fn new(raw: u64) -> Option<Self> {
        NonZeroU64::new(raw).map(Self)
    }

    pub fn get(self) -> u64 {
        self.0.get()
    }
}

impl fmt::Display for ObjectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{}", self.0.get())
    }
}

/// Unique identifier for every materialized n-ary fact tuple in the network.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FactId(pub NonZeroU64);

impl FactId {
    pub fn new(raw: u64) -> Option<Self> {
        NonZeroU64::new(raw).map(Self)
    }

    pub fn get(self) -> u64 {
        self.0.get()
    }
}

impl fmt::Display for FactId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "F{}", self.0.get())
    }
}

/// Class category (`CATEG` in `nucleo.htm:279-299`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Categ {
    /// Named domain entities (default).
    Item,
    /// Unnamed structural objects displayed as `#id`.
    Data,
    /// Abstract superclass supporting multiple inheritance via `ISA`.
    Super,
    /// Scalar values (`INT`, `NUM`, `STR`).
    Value,
}

impl Categ {
    pub fn as_str(self) -> &'static str {
        match self {
            Categ::Item => "ITEM",
            Categ::Data => "DATA",
            Categ::Super => "SUPER",
            Categ::Value => "VALUE",
        }
    }

    pub fn from_str_name(s: &str) -> Option<Self> {
        match s {
            "ITEM" => Some(Categ::Item),
            "DATA" => Some(Categ::Data),
            "SUPER" => Some(Categ::Super),
            "VALUE" => Some(Categ::Value),
            _ => None,
        }
    }
}

impl fmt::Display for Categ {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Aspect cardinality / role category (`ATYPE` in `nucleo.htm:301-321`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AspectType {
    /// Single value per object in this slot (bare syntax).
    Uniq,
    /// Multi-valued set with deterministic sorted order (`{...}`).
    Set,
    /// Multi-valued list preserving insertion / `MOVE` order (`(...)`).
    List,
    /// Target/computed slot (`[...]`).
    Target,
}

impl AspectType {
    pub fn as_str(self) -> &'static str {
        match self {
            AspectType::Uniq => "UNIQ",
            AspectType::Set => "SET",
            AspectType::List => "LIST",
            AspectType::Target => "TARGET",
        }
    }
}

impl fmt::Display for AspectType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Relation category (`LTYPE` in `nucleo.htm:323-339`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LinkType {
    /// Materialized relation stored in the network (default).
    Real,
    /// Virtual computed association (`:-`).
    Virt,
    /// Built-in primitive operation (19 primitives).
    Prim,
    /// Transient transactional event relation (`rules.htm:92-93`).
    Event,
}

impl LinkType {
    pub fn as_str(self) -> &'static str {
        match self {
            LinkType::Real => "REAL",
            LinkType::Virt => "VIRT",
            LinkType::Prim => "PRIM",
            LinkType::Event => "EVENT",
        }
    }
}

impl fmt::Display for LinkType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Scalar value carried by `INT`, `NUM`, `STR` objects (`nucleo.htm`, `ddl.htm:416-425`).
#[derive(Debug, Clone)]
pub enum Value {
    Int(i64),
    Num(f64),
    Str(String),
}

impl Value {
    fn canonical_f64(v: f64) -> f64 {
        if v == 0.0 {
            0.0
        } else {
            v
        }
    }

    pub fn num(v: f64) -> Self {
        Value::Num(Self::canonical_f64(v))
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Int(i) => Some(*i as f64),
            Value::Num(n) => Some(*n),
            Value::Str(s) => s.parse::<f64>().ok(),
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Int(i) => Some(*i),
            Value::Num(n) => Some(*n as i64),
            Value::Str(s) => s.parse::<i64>().ok(),
        }
    }

    pub fn to_abrial_string(&self) -> String {
        match self {
            Value::Int(i) => i.to_string(),
            Value::Num(n) => {
                let s = format!("{n}");
                if s.contains('.') || s.contains('e') || s.contains('E') {
                    s
                } else {
                    format!("{s}.0")
                }
            }
            Value::Str(s) => s.clone(),
        }
    }

    pub fn format_ddl(&self) -> String {
        match self {
            Value::Int(i) => i.to_string(),
            Value::Num(n) => {
                let s = format!("{n}");
                if s.contains('.') {
                    s
                } else {
                    format!("{s}.0")
                }
            }
            Value::Str(s) => {
                let escaped = s
                    .replace('\\', "\\\\")
                    .replace('"', "\\\"")
                    .replace('\n', "\\n")
                    .replace('\r', "\\r")
                    .replace('\t', "\\t");
                format!("\"{escaped}\"")
            }
        }
    }
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::Num(a), Value::Num(b)) => {
                Self::canonical_f64(*a).to_bits() == Self::canonical_f64(*b).to_bits()
            }
            (Value::Str(a), Value::Str(b)) => a == b,
            _ => false,
        }
    }
}

impl Eq for Value {}

impl Hash for Value {
    fn hash<H: Hasher>(&self, state: &mut H) {
        std::mem::discriminant(self).hash(state);
        match self {
            Value::Int(i) => i.hash(state),
            Value::Num(n) => Self::canonical_f64(*n).to_bits().hash(state),
            Value::Str(s) => s.hash(state),
        }
    }
}

impl PartialOrd for Value {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Value {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Value::Int(a), Value::Int(b)) => a.cmp(b),
            (Value::Num(a), Value::Num(b)) => {
                Self::canonical_f64(*a).total_cmp(&Self::canonical_f64(*b))
            }
            (Value::Str(a), Value::Str(b)) => a.cmp(b),
            (Value::Int(_), Value::Num(_) | Value::Str(_)) => Ordering::Less,
            (Value::Num(_), Value::Int(_)) => Ordering::Greater,
            (Value::Num(_), Value::Str(_)) => Ordering::Less,
            (Value::Str(_), Value::Int(_) | Value::Num(_)) => Ordering::Greater,
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.format_ddl())
    }
}

/// Configuration controlling Nucleo compatibility mode.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NucleoConfig {
    /// When `true`, strictly loads the `nucleo.htm` (v1.6) core without v3.0 `NICKNAME`/`COMMENT`.
    /// When `false` (default), includes `NICKNAME` and `COMMENT` so Abrial 3.0 files such as `TestDB.ab` load cleanly.
    pub strict_v16: bool,
}
