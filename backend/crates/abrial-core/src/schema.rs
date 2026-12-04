use crate::ddl::ast::{AssociationClause, RuleAst};
use crate::ids::{AspectType, Categ, FactId, LinkType, ObjectId, Value};

/// Column layout reference inside a `CLASS(Rel\Aspect, ...)` declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassColumnSpec {
    pub link_name: String,
    pub aspect_name: String,
}

/// Aspect structural form encoding all 10 DDL forms (`ddl.htm:146-276`) plus `[*T]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AspectForm {
    pub aspect_type: AspectType,
    /// True for owning ("holding") aspects (bare / `{T}` / `(T)` without `&` or `*`).
    pub hold: bool,
    /// True for non-owning references (`&`).
    pub is_ref: bool,
    /// True for required input source aspects (`*`) in virtual associations.
    pub is_source: bool,
    pub domain_class: ObjectId,
    pub domain_name: String,
    pub is_poly: bool,
    pub is_local: bool,
}

impl AspectForm {
    pub fn format_ddl(&self) -> String {
        let prefix = if self.is_source {
            "*"
        } else if self.is_ref {
            "&"
        } else {
            ""
        };
        let inner = format!("{prefix}{}", self.domain_name);
        match self.aspect_type {
            AspectType::Uniq => inner,
            AspectType::Set => format!("{{{inner}}}"),
            AspectType::List => format!("({inner})"),
            AspectType::Target => format!("[{inner}]"),
        }
    }
}

/// Metadata descriptor for one named position (aspect / slot) of an n-ary relation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AspectDef {
    pub id: ObjectId,
    pub name: String,
    pub index: usize,
    pub form: AspectForm,
    pub param_names: Vec<String>,
}

/// Metadata descriptor for an n-ary relation (`LINK`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkDef {
    pub id: ObjectId,
    pub name: String,
    pub ltype: LinkType,
    pub aspects: Vec<AspectDef>,
    /// Each key is a list of aspect indices whose combination must be unique across facts.
    pub keys: Vec<Vec<usize>>,
    pub is_nucleo: bool,
}

impl LinkDef {
    pub fn arity(&self) -> usize {
        self.aspects.len()
    }

    pub fn aspect_index(&self, name: &str) -> Option<usize> {
        self.aspects.iter().position(|a| a.name == name)
    }
}

/// Metadata descriptor for a `CLASS`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassDef {
    pub id: ObjectId,
    pub name: String,
    pub categ: Categ,
    pub columns: Vec<ClassColumnSpec>,
    pub genlk_name: Option<String>,
    pub genlk_id: Option<ObjectId>,
    pub parents: Vec<ObjectId>,
    pub is_nucleo: bool,
}

/// Stored entity record in the semantic network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectRecord {
    pub id: ObjectId,
    pub class_id: ObjectId,
    pub name: Option<String>,
    pub parent_scope: Option<ObjectId>,
    pub value: Option<Value>,
    pub is_nucleo: bool,
}

/// Materialized n-ary fact tuple `Rel(arg_0, ..., arg_{n-1})`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactRecord {
    pub id: FactId,
    pub link_id: ObjectId,
    pub args: Vec<ObjectId>,
    pub is_nucleo: bool,
    pub is_event: bool,
}

/// Runtime definition for a virtual relation (`VR` / association).
#[derive(Debug, Clone, PartialEq)]
pub struct AssociationDef {
    pub link_id: ObjectId,
    pub link_name: String,
    pub clauses: Vec<AssociationClause>,
}

/// Runtime definition for a production rule (`RULE`).
#[derive(Debug, Clone, PartialEq)]
pub struct RuleDef {
    pub id: ObjectId,
    pub name: String,
    pub ast: RuleAst,
    pub is_nucleo: bool,
}
