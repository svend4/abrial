//! Abstract syntax tree for the Abris 1 macro & template language (`abrisman.htm`).

/// A parsed Abris 1 macro template: a sequence of raw text fragments and macro tags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template {
    pub nodes: Vec<TemplateNode>,
}

/// One element inside a macro template body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemplateNode {
    /// Literal verbatim text outside `<#...>`.
    Text(String),
    /// Simple macro tag `<# expr >`.
    Tag(Expr),
    /// Compound operator tag `<#OP args...> body [<#ELSE> else_body] <#/>`.
    Compound {
        op: String,
        args: Vec<Arg>,
        body: Template,
        else_body: Option<Template>,
    },
    /// `<#BREAK>` marker inside a loop body (suppresses remaining output on the final step).
    Break,
}

/// An argument to a call, primitive, or compound operator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Arg {
    /// Positional argument expression.
    Positional(Expr),
    /// Named (keyword) argument `Key=expr` (or assignment in `SET`/`GLOB`/unnamed calls).
    Named { name: String, value: Expr },
}

/// The predicate head of an Abris 1 call expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallHead {
    /// Named primitive, variable, function, or macro (`Foo`).
    Name(String),
    /// 1-based positional parameter reference (`(1)`, `<#2>`).
    PositionalParam(usize),
    /// Implicit unnamed operation (`TEXT` + `SET`), triggered by `"..."`, `(...)`, `k=v`, `\`, or number after binary op.
    Unnamed,
    /// Variable predicate `<expr>` — evaluates `expr` to a method/variable/primitive name.
    DynName(Box<Expr>),
    /// Dynamic macro predicate `<#expr>` — evaluates `expr` to macro template text and runs it.
    DynMacro(Box<Expr>),
}

/// Left-associative binary pipeline operators (`abrisman.htm:942-1011`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    /// `;` (`DO`): discard left, evaluate & return right.
    Seq,
    /// `,` (`TEXT`): concatenate left and right.
    Concat,
    /// `&` (`AND`): if left is non-empty, evaluate & return right, else `""`.
    And,
    /// `|` (`OR`): if left is non-empty, return left, else evaluate & return right.
    Or,
    /// `+` (`SUM`): numeric addition.
    Add,
    /// `-` (`SUB`): numeric subtraction.
    Sub,
    /// `*` (`MUL`): numeric multiplication.
    Mul,
    /// `/` (`DIV`): numeric division.
    Div,
    /// `.` (`ON`): evaluate right in object context returned by left.
    On,
}

/// An Abris 1 expression inside `<#...>`, `(...)`, or `<...>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expr {
    /// Empty expression `()` → `""`.
    Empty,
    /// Literal string (quoted `"..."`, bare word/number in arg position, or `\` newline).
    Literal(String),
    /// Call expression `(Head arg1 arg2 k=v ...)`.
    Call { head: CallHead, args: Vec<Arg> },
    /// Left-associative binary pipeline expression `left op right`.
    BinOp {
        op: BinOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
}

impl Template {
    /// Returns `true` if this template (recursively inside non-loop blocks) contains a `<#PORTION>` tag.
    pub fn has_portion(&self) -> bool {
        self.nodes.iter().any(|n| match n {
            TemplateNode::Compound {
                op,
                body,
                else_body,
                ..
            } => {
                if op == "PORTION" {
                    return true;
                }
                if is_loop_op(op) || op == "MACRO" || op == "XXX" {
                    return false;
                }
                body.has_portion() || else_body.as_ref().is_some_and(Template::has_portion)
            }
            _ => false,
        })
    }
}

/// Returns `true` if `op` (uppercase) is a compound loop operator.
pub fn is_loop_op(op: &str) -> bool {
    matches!(
        op,
        "FOR"
            | "WHILE"
            | "FORALLASP"
            | "FORNEMPASP"
            | "FOREACH"
            | "FORALLOBJ"
            | "FORASP"
            | "FORLINE"
            | "FORCLASSES"
            | "SCAN"
    )
}

/// Returns `true` if `op` (uppercase) is a compound macro-tag operator accepting a body up to `<#/>`.
pub fn is_compound_op(op: &str) -> bool {
    matches!(
        op,
        "MACRO"
            | "IF"
            | "IFNOT"
            | "FOR"
            | "WHILE"
            | "FORALLASP"
            | "FORNEMPASP"
            | "FOREACH"
            | "FORALLOBJ"
            | "FORASP"
            | "FORLINE"
            | "FORCLASSES"
            | "FOROBJ"
            | "FORDB"
            | "SCAN"
            | "PORTION"
            | "HREF"
            | "XXX"
    )
}
