use crate::tx::TxTraceEvent;
use std::fmt;

pub type AbrialResult<T> = Result<T, AbrialError>;

#[derive(Debug)]
pub enum AbrialError {
    Parse {
        line: usize,
        col: usize,
        message: String,
    },
    Schema(String),
    ImmutableNucleo(String),
    IsaCycle(String),
    UniqViolation {
        link: String,
        aspect: String,
        object: String,
    },
    KeyViolation {
        link: String,
    },
    HoldingAspectProtected {
        link: String,
        aspect: String,
    },
    ArityMismatch {
        relation: String,
        expected: usize,
        actual: usize,
    },
    DomainMismatch {
        link: String,
        aspect: String,
        expected: String,
        actual: String,
    },
    Query(String),
    UnboundAssociation(String),
    StepLimitExceeded(usize),
    TransactionRollback {
        reason: String,
        trace: Vec<String>,
        events: Vec<TxTraceEvent>,
    },
    TrustViolation {
        code: String,
        message: String,
    },
    Io(std::io::Error),
}

impl fmt::Display for AbrialError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse { line, col, message } => {
                write!(f, "DDL parse error at {line}:{col}: {message}")
            }
            Self::Schema(msg) => write!(f, "schema error: {msg}"),
            Self::ImmutableNucleo(msg) => write!(f, "immutable Nucleo violation: {msg}"),
            Self::IsaCycle(cls) => write!(f, "ISA inheritance cycle detected involving class '{cls}'"),
            Self::UniqViolation {
                link,
                aspect,
                object,
            } => write!(
                f,
                "UNIQ aspect constraint violated on '{link}.{aspect}' for object {object}"
            ),
            Self::KeyViolation { link } => {
                write!(f, "KEY constraint violated on relation '{link}'")
            }
            Self::HoldingAspectProtected { link, aspect } => write!(
                f,
                "holding aspect '{link}.{aspect}' cannot be deleted directly without deleting the owning link"
            ),
            Self::ArityMismatch {
                relation,
                expected,
                actual,
            } => write!(
                f,
                "arity mismatch for '{relation}': expected {expected}, got {actual}"
            ),
            Self::DomainMismatch {
                link,
                aspect,
                expected,
                actual,
            } => write!(
                f,
                "domain mismatch on '{link}.{aspect}': expected '{expected}', got '{actual}'"
            ),
            Self::Query(msg) => write!(f, "query error: {msg}"),
            Self::UnboundAssociation(name) => write!(
                f,
                "association '{name}' is not computable with current bound arguments (requires all '*' source aspects and at least one non-target aspect)"
            ),
            Self::StepLimitExceeded(limit) => write!(f, "recursion or step limit ({limit}) exceeded"),
            Self::TransactionRollback { reason, .. } => {
                write!(f, "transaction rolled back: {reason}")
            }
            Self::TrustViolation { code, message } => {
                write!(f, "trust violation [{code}]: {message}")
            }
            Self::Io(err) => write!(f, "I/O error: {err}"),
        }
    }
}

impl std::error::Error for AbrialError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for AbrialError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}
