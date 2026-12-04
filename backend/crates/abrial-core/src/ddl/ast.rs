use crate::custom_prim::CustomPrimitiveDef;
use crate::ids::AspectType;

/// 1-based source position in a `.AB` DDL file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Span {
    pub line: usize,
    pub col: usize,
}

/// Top-level statement in a `.AB` DDL source.
#[derive(Debug, Clone, PartialEq)]
pub enum Statement {
    ClassDecl(ClassDeclAst),
    LinkDecl(LinkDeclAst),
    ObjectDecl(ObjectDeclAst),
    StructDecl(StructDeclAst),
    Fact(FactAst),
    Association(AssociationClause),
    Rule(RuleAst),
    Test(TestCaseAst),
    CustomPrimitive(CustomPrimitiveAst),
}

/// Declarative DB-stored custom primitive (`Name:PRIMITIVE(...)`, Stage 9C / `B-8`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomPrimitiveAst {
    pub def: CustomPrimitiveDef,
    pub span: Span,
}

/// Anonymous DATA/STRUCT declaration: `#42:ClassName`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructDeclAst {
    pub id: u64,
    pub class_name: String,
    pub span: Span,
}

/// `Name:CLASS(Rel\Aspect, ..., GENLK=RelName)`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassDeclAst {
    pub name: String,
    pub columns: Vec<(String, String)>,
    pub genlk: Option<String>,
    pub span: Span,
}

/// One aspect entry inside `Name:LINK(...)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AspectSpecAst {
    pub name: String,
    pub param_names: Vec<String>,
    pub aspect_type: AspectType,
    pub hold: bool,
    pub is_ref: bool,
    pub is_source: bool,
    pub domain_name: String,
}

/// `Name:LINK(Aspect1:Form1, ..., KEY(A, B))`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkDeclAst {
    pub name: String,
    pub aspects: Vec<AspectSpecAst>,
    pub keys: Vec<Vec<String>>,
    pub span: Span,
}

/// `ObjName:ClassName` or `Parent\Child:ClassName`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectDeclAst {
    pub path: Vec<String>,
    pub class_name: String,
    pub span: Span,
}

/// Optional trailing temporal & confidence annotations on a ground fact (`@VALID`, `@TTL`, `@CONF`, Stage 9D).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FactMetaAst {
    pub valid_from: Option<i64>,
    pub valid_to: Option<i64>,
    pub ttl_seconds: Option<u64>,
    pub created_at: Option<i64>,
    pub on_expire_event: Option<String>,
    pub confidence: Option<f64>,
}

/// Ground fact `Rel(arg1, arg2, ...)` or named-role `Rel(Role1=arg1, Role2=arg2)`
/// with optional Stage 9D `@VALID(...)` / `@TTL(...)` / `@CONF(...)` annotations.
#[derive(Debug, Clone, PartialEq)]
pub struct FactAst {
    pub rel_name: String,
    pub args: Vec<TermAst>,
    /// Optional per-argument aspect role names (`B1` v3.5 extension); empty for classic positional facts.
    pub arg_roles: Vec<Option<String>>,
    /// Optional temporal/confidence metadata (`@VALID`/`@TTL`/`@CONF`, Stage 9D); `None` for classic facts.
    pub meta: Option<FactMetaAst>,
    pub span: Span,
}

/// Quantifier prefix on a condition or action atom (`ddl.htm:532-545`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Quantifier {
    #[default]
    None,
    /// `~` Negation as failure.
    Neg,
    /// `^` Existential / once (cut after first solution).
    Once,
    /// `@` Universal side-effect loop (always succeeds).
    Rep,
}

/// Single condition or action atom inside an association or rule.
#[derive(Debug, Clone, PartialEq)]
pub struct CondAtomAst {
    pub quantifier: Quantifier,
    pub rel_name: String,
    pub args: Vec<TermAst>,
    /// Optional per-argument aspect role names (`B1` v3.5 extension); empty for classic positional calls.
    pub arg_roles: Vec<Option<String>>,
    pub span: Span,
}

/// Virtual relation clause: `Rel(P1, P2) :- Cond1, Cond2.`
#[derive(Debug, Clone, PartialEq)]
pub struct AssociationClause {
    pub rel_name: String,
    pub head_args: Vec<TermAst>,
    /// Optional per-argument aspect role names on the head (`B1` v3.5 extension).
    pub head_roles: Vec<Option<String>>,
    pub body: Vec<CondAtomAst>,
    pub span: Span,
}

/// Production rule: `Name:RULE([PRIORITY=N, ENABLED=bool, REQUIRE(...), ENSURE(...);] Lhs => Alt1 | Alt2)`
#[derive(Debug, Clone, PartialEq)]
pub struct RuleAst {
    pub name: String,
    pub priority: i32,
    pub enabled: bool,
    pub require: Vec<CondAtomAst>,
    pub ensure: Vec<CondAtomAst>,
    pub lhs: Vec<CondAtomAst>,
    pub alternatives: Vec<Vec<CondAtomAst>>,
    pub span: Span,
}

/// Action inside a declarative `Name:TEST(...)` verification case (`Dir 22`).
#[derive(Debug, Clone, PartialEq)]
pub enum TestActionAst {
    Assert(FactAst),
    Event(FactAst),
    Retract(FactAst),
}

/// Assertion inside a declarative `Name:TEST(...)` verification case (`Dir 22`).
#[derive(Debug, Clone, PartialEq)]
pub enum TestExpectAst {
    QueryNonEmpty(CondAtomAst),
    QueryEmpty(CondAtomAst),
    Rollback,
}

/// Declarative rule/schema verification test case stored inside `.AB` DDL.
#[derive(Debug, Clone, PartialEq)]
pub struct TestCaseAst {
    pub name: String,
    pub actions: Vec<TestActionAst>,
    pub expects: Vec<TestExpectAst>,
    pub span: Span,
}

/// Term inside a fact, association head/body, or rule condition/action.
#[derive(Debug, Clone, PartialEq)]
pub enum TermAst {
    Int(i64),
    Num(f64),
    Str(String),
    StructId {
        id: u64,
        class_qualifier: Option<String>,
    },
    Ident {
        path: Vec<String>,
        class_qualifier: Option<String>,
    },
}

impl TermAst {
    pub fn simple_ident(&self) -> Option<&str> {
        match self {
            TermAst::Ident {
                path,
                class_qualifier: None,
            } if path.len() == 1 => Some(path[0].as_str()),
            _ => None,
        }
    }
}
