//! Abris 1 macro evaluation runtime: call frames, OOP ISA method dispatch, loop/PORTION streams,
//! SCAN stack, safety budgets, and DB cursor navigation (`abrisman.htm`).

use crate::aggregate::{apply_index_chain, bool_str, format_num, is_truthy, parse_num, IndexStep};
use crate::ast::{Arg, BinOp, CallHead, Expr, Template, TemplateNode};
use crate::builtins;
use crate::library::get_db_macro;
use crate::parser::{parse_template, ParseError};
use abrial_core::{AbrialError, FactId, NavVirtualTuple, Network, ObjectId};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Maximum hard ceiling on steps accepted via external APIs.
pub const HARD_MAX_STEPS: usize = 200_000;
/// Default execution step budget.
pub const DEFAULT_MAX_STEPS: usize = 50_000;
/// Default call recursion depth limit.
pub const DEFAULT_MAX_DEPTH: usize = 64;
/// Default output size ceiling (2 MiB).
pub const DEFAULT_MAX_OUTPUT_BYTES: usize = 2 * 1024 * 1024;

/// Errors produced during Abris 1 macro parsing or execution.
#[derive(Debug, Clone)]
pub enum MacroError {
    Parse(ParseError),
    StepLimitExceeded(usize),
    DepthLimitExceeded(usize),
    OutputLimitExceeded(usize),
    MutationNotAllowed(String),
    Database(String),
    MethodNotFound(String),
}

impl std::fmt::Display for MacroError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse(e) => write!(f, "{e}"),
            Self::StepLimitExceeded(n) => write!(f, "macro execution exceeded step limit ({n})"),
            Self::DepthLimitExceeded(n) => {
                write!(f, "macro execution exceeded recursion depth limit ({n})")
            }
            Self::OutputLimitExceeded(n) => {
                write!(f, "macro output exceeded size limit ({n} bytes)")
            }
            Self::MutationNotAllowed(op) => write!(
                f,
                "DB mutation primitive '{op}' is disabled (enable allow_mutations to permit writes)"
            ),
            Self::Database(msg) => write!(f, "database error: {msg}"),
            Self::MethodNotFound(m) => write!(f, "macro/method '{m}' not found"),
        }
    }
}

impl std::error::Error for MacroError {}

impl From<ParseError> for MacroError {
    fn from(e: ParseError) -> Self {
        Self::Parse(e)
    }
}

impl From<AbrialError> for MacroError {
    fn from(e: AbrialError) -> Self {
        Self::Database(e.to_string())
    }
}

pub type MacroResult<T> = Result<T, MacroError>;

/// Configuration and initial execution context for evaluating an Abris 1 macro.
#[derive(Debug, Clone)]
pub struct MacroOptions {
    pub allow_mutations: bool,
    pub max_steps: usize,
    pub max_depth: usize,
    pub max_output_bytes: usize,
    pub initial_object: Option<ObjectId>,
    pub initial_aspect: Option<ObjectId>,
    pub macname: String,
    pub env: BTreeMap<String, String>,
    pub globals: BTreeMap<String, String>,
    pub args: Vec<String>,
    pub external_libs: HashMap<String, String>,
}

impl Default for MacroOptions {
    fn default() -> Self {
        Self {
            allow_mutations: false,
            max_steps: DEFAULT_MAX_STEPS,
            max_depth: DEFAULT_MAX_DEPTH,
            max_output_bytes: DEFAULT_MAX_OUTPUT_BYTES,
            initial_object: None,
            initial_aspect: None,
            macname: "_EVAL".to_string(),
            env: BTreeMap::new(),
            globals: BTreeMap::new(),
            args: Vec::new(),
            external_libs: HashMap::new(),
        }
    }
}

/// Structured output returned after evaluating an Abris 1 macro template or method.
#[derive(Debug, Clone)]
pub struct MacroEvalReport {
    pub output: String,
    pub mutated: bool,
    pub steps: usize,
    pub resolved_method: Option<String>,
    pub globals: BTreeMap<String, String>,
    pub result: String,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

/// A dynamically defined callable (`<#FUNC>` or `<#MACRO>`).
#[derive(Debug, Clone)]
pub(crate) enum CallableDef {
    Func(Expr),
    Macro {
        header_params: Vec<Arg>,
        body: Template,
    },
}

/// One call frame on the runtime stack.
#[derive(Debug, Clone)]
pub(crate) struct Frame {
    pub locals: BTreeMap<String, String>,
    pub positional: Vec<String>,
    pub defs: HashMap<String, CallableDef>,
}

impl Frame {
    pub fn new(positional: Vec<String>, named: BTreeMap<String, String>) -> Self {
        Self {
            locals: named,
            positional,
            defs: HashMap::new(),
        }
    }
}

/// Active fact cursor inside `FORASP`/`FORLINE`/`FOREACH`/`FORALLOBJ` so `AT TO=` and `AT NEAR=`
/// resolve sibling elements and relative offsets accurately (`abrisref.htm` AT).
#[derive(Debug, Clone)]
pub(crate) struct FactCursor {
    pub link_id: ObjectId,
    pub src_aspect_idx: usize,
    pub src_obj: ObjectId,
    pub pos_0based: usize,
    pub facts: Vec<FactId>,
    pub virt_rows: Vec<NavVirtualTuple>,
}

impl FactCursor {
    pub fn total(&self) -> usize {
        if !self.virt_rows.is_empty() {
            self.virt_rows.len()
        } else {
            self.facts.len()
        }
    }
}

/// One step item consumed by `<#PORTION>` or a standard DB/SCAN loop.
#[derive(Debug, Clone)]
pub(crate) enum LoopStepItem {
    /// Dummy empty step emitted when a `<#PORTION>` pads an incomplete final chunk (`OBJ == 0`).
    EmptyPad,
    /// Object step (`FOREACH`/`FORALLOBJ`/`FORCLASSES`), with optional fact cursor.
    Object {
        obj: Option<ObjectId>,
        aspect: Option<ObjectId>,
        fact_cursor: Option<FactCursor>,
    },
    /// Aspect step (`FORALLASP`/`FORNEMPASP`).
    Aspect { obj: ObjectId, slot_id: ObjectId },
    /// `SCAN` step (`KEY`, `VALUE`, optional `VAR` / `DIV`).
    Scan {
        key: String,
        value: String,
        div: String,
        var_name: Option<String>,
        div_name: Option<String>,
    },
}

#[derive(Debug, Clone)]
pub(crate) struct PortionStream {
    pub items: Vec<LoopStepItem>,
    pub next_idx: usize,
    pub body_ret_expr: Option<Expr>,
}

#[derive(Debug, Clone)]
pub(crate) struct ScanFrame {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone)]
pub(crate) struct LoopMeta {
    pub is_last: bool,
    pub break_hit: bool,
}

/// In-memory file buffer for safe `FILE LIST`/`REC`/`NDX` operations (`abrisman.htm:2050-2062`).
#[derive(Debug, Clone)]
pub(crate) enum MemFile {
    List(String),
    Rec(String),
}

/// Evaluates an Abris 1 template string against `net`.
/// When `options.allow_mutations` is enabled, any runtime/parse error atomically rolls `net`
/// back to its pre-evaluation state so direct library callers never observe partial mutations.
pub fn eval_template(
    net: &mut Network,
    template_src: &str,
    options: MacroOptions,
) -> MacroResult<MacroEvalReport> {
    let tpl = parse_template(template_src)?;
    let backup = if options.allow_mutations {
        Some(net.clone())
    } else {
        None
    };
    let result = (|| {
        let mut rt = Runtime::new(net, options);
        let output = rt.eval_template(&tpl)?;
        Ok(rt.into_report(output, None))
    })();
    if result.is_err() {
        if let Some(orig) = backup {
            *net = orig;
        }
    }
    result
}

/// Evaluates a named method (resolved via OOP ISA dispatch from DB `MACRO\MACRO` or `external_libs`)
/// against `net`.
/// When `options.allow_mutations` is enabled, any runtime/parse error atomically rolls `net` back.
pub fn eval_method(
    net: &mut Network,
    method_name: &str,
    mut options: MacroOptions,
) -> MacroResult<MacroEvalReport> {
    if options.macname == "_EVAL" {
        options.macname = method_name.to_string();
    }
    let pos_args = options.args.clone();
    let named_args = options.env.clone();
    let backup = if options.allow_mutations {
        Some(net.clone())
    } else {
        None
    };
    let result = (|| {
        let mut rt = Runtime::new(net, options);

        let (resolved_name, src) = rt
            .resolve_library_method(method_name)
            .ok_or_else(|| MacroError::MethodNotFound(method_name.to_string()))?;

        let tpl = parse_template(&src)?;
        rt.frames.push(Frame::new(pos_args, named_args));
        let output = rt.eval_template(&tpl);
        rt.frames.pop();
        let output = output?;
        Ok(rt.into_report(output, Some(resolved_name)))
    })();
    if result.is_err() {
        if let Some(orig) = backup {
            *net = orig;
        }
    }
    result
}

/// Live Abris 1 execution state bound to `&mut Network`.
pub(crate) struct Runtime<'a> {
    pub net: &'a mut Network,
    pub allow_mutations: bool,
    pub max_steps: usize,
    pub max_depth: usize,
    pub max_output_bytes: usize,
    pub steps: usize,
    pub use_depth: usize,
    pub mutated: bool,
    pub macname: String,

    pub frames: Vec<Frame>,
    pub globals: BTreeMap<String, String>,
    pub env: BTreeMap<String, String>,
    pub result_buf: String,
    pub error_buf: String,
    pub warnings: Vec<String>,
    pub external_libs: HashMap<String, String>,
    pub mem_files: HashMap<String, MemFile>,

    pub current_obj: Option<ObjectId>,
    pub current_aspect: Option<ObjectId>,
    pub aspect_owner_obj: Option<ObjectId>,
    pub fact_cursor: Option<FactCursor>,
    pub scan_stack: Vec<ScanFrame>,
    pub loop_stack: Vec<LoopMeta>,
    pub portion_stack: Vec<PortionStream>,
}

impl<'a> Runtime<'a> {
    pub fn new(net: &'a mut Network, options: MacroOptions) -> Self {
        let mut root_locals = options.env.clone();
        // Top-level ENV parameters are also visible as local vars in the main macro (`abrisman.htm:1370`).
        root_locals.entry("MACNAME".to_string()).or_default();
        if root_locals.get("MACNAME").is_some_and(String::is_empty) {
            root_locals.remove("MACNAME");
        }
        Self {
            net,
            allow_mutations: options.allow_mutations,
            max_steps: options.max_steps.clamp(1, HARD_MAX_STEPS),
            max_depth: options.max_depth.clamp(1, 256),
            max_output_bytes: options.max_output_bytes.clamp(1024, 16 * 1024 * 1024),
            steps: 0,
            use_depth: 0,
            mutated: false,
            macname: options.macname,
            frames: vec![Frame::new(options.args, root_locals)],
            globals: options.globals,
            env: options.env,
            result_buf: String::new(),
            error_buf: String::new(),
            warnings: Vec::new(),
            external_libs: options.external_libs,
            mem_files: HashMap::new(),
            current_obj: options.initial_object,
            current_aspect: options.initial_aspect,
            aspect_owner_obj: None,
            fact_cursor: None,
            scan_stack: Vec::new(),
            loop_stack: Vec::new(),
            portion_stack: Vec::new(),
        }
    }

    pub fn into_report(self, output: String, resolved_method: Option<String>) -> MacroEvalReport {
        let errors = if self.error_buf.is_empty() {
            Vec::new()
        } else {
            self.error_buf.lines().map(str::to_string).collect()
        };
        MacroEvalReport {
            output,
            mutated: self.mutated,
            steps: self.steps,
            resolved_method,
            globals: self.globals,
            result: self.result_buf,
            errors,
            warnings: self.warnings,
        }
    }

    pub fn tick(&mut self) -> MacroResult<()> {
        self.steps += 1;
        if self.steps > self.max_steps {
            return Err(MacroError::StepLimitExceeded(self.max_steps));
        }
        Ok(())
    }

    pub fn check_output_len(&self, len: usize) -> MacroResult<()> {
        if len > self.max_output_bytes {
            return Err(MacroError::OutputLimitExceeded(self.max_output_bytes));
        }
        Ok(())
    }

    pub fn require_mutations(&self, op: &str) -> MacroResult<()> {
        if !self.allow_mutations {
            return Err(MacroError::MutationNotAllowed(op.to_string()));
        }
        Ok(())
    }

    pub fn frame(&self) -> &Frame {
        self.frames.last().expect("at least one call frame")
    }

    pub fn frame_mut(&mut self) -> &mut Frame {
        self.frames.last_mut().expect("at least one call frame")
    }

    pub fn is_break_active(&self) -> bool {
        self.loop_stack.last().is_some_and(|m| m.break_hit)
    }

    /// Evaluates a parsed macro template, appending rendered output cleanly.
    pub fn eval_template(&mut self, tpl: &Template) -> MacroResult<String> {
        let mut out = String::new();
        for node in &tpl.nodes {
            if self.is_break_active() {
                break;
            }
            self.tick()?;
            match node {
                TemplateNode::Text(t) => {
                    self.check_output_len(out.len() + t.len())?;
                    out.push_str(t);
                }
                TemplateNode::Break => {
                    if let Some(meta) = self.loop_stack.last_mut() {
                        if meta.is_last {
                            meta.break_hit = true;
                            break;
                        }
                    }
                }
                TemplateNode::Tag(expr) => {
                    let s = self.eval_expr(expr)?;
                    self.check_output_len(out.len() + s.len())?;
                    out.push_str(&s);
                }
                TemplateNode::Compound {
                    op,
                    args,
                    body,
                    else_body,
                } => {
                    let s = builtins::eval_compound(self, op, args, body, else_body.as_ref())?;
                    self.check_output_len(out.len() + s.len())?;
                    out.push_str(&s);
                }
            }
        }
        Ok(out)
    }

    /// Evaluates an Abris 1 expression.
    pub fn eval_expr(&mut self, expr: &Expr) -> MacroResult<String> {
        self.tick()?;
        match expr {
            Expr::Empty => Ok(String::new()),
            Expr::Literal(s) => Ok(s.clone()),
            Expr::Call { head, args } => self.eval_call(head, args),
            Expr::BinOp { op, left, right } => self.eval_binop(*op, left, right),
        }
    }

    fn eval_binop(&mut self, op: BinOp, left: &Expr, right: &Expr) -> MacroResult<String> {
        match op {
            BinOp::Seq => {
                let _ = self.eval_expr(left)?;
                if self.is_break_active() {
                    return Ok(String::new());
                }
                self.eval_expr(right)
            }
            BinOp::Concat => {
                let l = self.eval_expr(left)?;
                if self.is_break_active() {
                    return Ok(l);
                }
                let r = self.eval_expr(right)?;
                self.check_output_len(l.len() + r.len())?;
                Ok(format!("{l}{r}"))
            }
            BinOp::And => {
                let l = self.eval_expr(left)?;
                if is_truthy(&l) {
                    self.eval_expr(right)
                } else {
                    Ok(String::new())
                }
            }
            BinOp::Or => {
                let l = self.eval_expr(left)?;
                if is_truthy(&l) {
                    Ok(l)
                } else {
                    self.eval_expr(right)
                }
            }
            BinOp::Add => {
                let l = parse_num(&self.eval_expr(left)?);
                let r = parse_num(&self.eval_expr(right)?);
                Ok(format_num(l + r))
            }
            BinOp::Sub => {
                let l = parse_num(&self.eval_expr(left)?);
                let r = parse_num(&self.eval_expr(right)?);
                Ok(format_num(l - r))
            }
            BinOp::Mul => {
                let l = parse_num(&self.eval_expr(left)?);
                let r = parse_num(&self.eval_expr(right)?);
                Ok(format_num(l * r))
            }
            BinOp::Div => {
                let l = parse_num(&self.eval_expr(left)?);
                let r = parse_num(&self.eval_expr(right)?);
                if r == 0.0 {
                    Ok(String::new())
                } else {
                    Ok(format_num(l / r))
                }
            }
            BinOp::On => {
                let l = self.eval_expr(left)?;
                let Some(oid) = parse_obj_id(&l) else {
                    return Ok(String::new());
                };
                if self.net.object(oid).is_none() {
                    return Ok(String::new());
                }
                let saved_obj = self.current_obj;
                let saved_fc = self.fact_cursor.clone();
                self.current_obj = Some(oid);
                self.fact_cursor = None;
                let res = self.eval_expr(right);
                self.current_obj = saved_obj;
                self.fact_cursor = saved_fc;
                res
            }
        }
    }

    fn eval_call(&mut self, head: &CallHead, args: &[Arg]) -> MacroResult<String> {
        match head {
            CallHead::Unnamed => self.eval_unnamed_text_set(args),
            CallHead::PositionalParam(n) => {
                let mut val = if *n > 0 {
                    self.frame()
                        .positional
                        .get(n - 1)
                        .cloned()
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                if args.is_empty() {
                    return Ok(val);
                }
                let steps = self.eval_index_steps(args)?;
                let (res, _) = apply_index_chain(&mut val, &steps);
                Ok(res)
            }
            CallHead::DynName(inner) => {
                let name = self.eval_expr(inner)?;
                let name = name.trim();
                if name.is_empty() {
                    return Ok(String::new());
                }
                self.dispatch_named(name, args)
            }
            CallHead::DynMacro(inner) => {
                let src = self.eval_expr(inner)?;
                if src.is_empty() {
                    return Ok(String::new());
                }
                let tpl = parse_template(&src)?;
                let (pos, named) = self.eval_eager_args(args)?;
                self.invoke_macro_template(&[], &tpl, pos, named)
            }
            CallHead::Name(name) => self.dispatch_named(name, args),
        }
    }

    /// Evaluates unnamed `( ... )` / `SET` / `TEXT` operation (`abrisman.htm:842-871`):
    /// positional args are evaluated and concatenated; named args `k=v` assign local variables
    /// sequentially left-to-right (returning nothing).
    pub fn eval_unnamed_text_set(&mut self, args: &[Arg]) -> MacroResult<String> {
        let mut out = String::new();
        for arg in args {
            if self.is_break_active() {
                break;
            }
            match arg {
                Arg::Positional(e) => {
                    let s = self.eval_expr(e)?;
                    self.check_output_len(out.len() + s.len())?;
                    out.push_str(&s);
                }
                Arg::Named { name, value } => {
                    let v = self.eval_expr(value)?;
                    self.frame_mut().locals.insert(name.clone(), v);
                }
            }
        }
        Ok(out)
    }

    /// Exact Abris 1 dispatch order (`abrisman.htm:1592-1637`):
    /// 1. Built-in primitive
    /// 2. Local variable (with optional aggregate index chain)
    /// 3. Global variable (with optional aggregate index chain)
    /// 4. Dynamic `FUNC`/`MACRO` definitions across call stack in OOP candidate order
    /// 5. Database `MACRO\MACRO` library in OOP candidate order
    /// 6. External in-memory library map in OOP candidate order
    pub fn dispatch_named(&mut self, name: &str, args: &[Arg]) -> MacroResult<String> {
        // 1. Built-in primitive
        if let Some(res) = builtins::try_eval_builtin(self, name, args)? {
            return Ok(res);
        }

        // 2. Local variable in current frame
        if self.frame().locals.contains_key(name) {
            if args.is_empty() {
                return Ok(self.frame().locals.get(name).cloned().unwrap_or_default());
            }
            let steps = self.eval_index_steps(args)?;
            let mut val = self.frame().locals.get(name).cloned().unwrap_or_default();
            let (res, mutated) = apply_index_chain(&mut val, &steps);
            if mutated {
                self.frame_mut().locals.insert(name.to_string(), val);
            }
            return Ok(res);
        }

        // 3. Global variable
        if self.globals.contains_key(name) {
            if args.is_empty() {
                return Ok(self.globals.get(name).cloned().unwrap_or_default());
            }
            let steps = self.eval_index_steps(args)?;
            let mut val = self.globals.get(name).cloned().unwrap_or_default();
            let (res, mutated) = apply_index_chain(&mut val, &steps);
            if mutated {
                self.globals.insert(name.to_string(), val);
            }
            return Ok(res);
        }

        // 4. Dynamic FUNC/MACRO definitions searched by OOP candidate order first, then call stack
        //    from innermost frame to outermost (`abrisman.htm:1621-1624`).
        let candidates = oop_candidates(self.net, self.current_obj, name);
        for cand in &candidates {
            for frame in self.frames.iter().rev() {
                if let Some(def) = frame.defs.get(cand).cloned() {
                    let (pos, named) = self.eval_eager_args(args)?;
                    return match def {
                        CallableDef::Func(expr) => self.invoke_func(&expr, pos, named),
                        CallableDef::Macro {
                            header_params,
                            body,
                        } => self.invoke_macro_template(&header_params, &body, pos, named),
                    };
                }
            }
        }

        // 5 & 6. DB `MACRO\MACRO` library, then external in-memory libraries, in OOP order.
        if let Some((_, src)) = self.resolve_library_method_from_candidates(&candidates) {
            let tpl = parse_template(&src)?;
            let (pos, named) = self.eval_eager_args(args)?;
            return self.invoke_macro_template(&[], &tpl, pos, named);
        }

        // Unresolved method/variable gracefully returns `""` (`abrisman.htm:610-612`).
        Ok(String::new())
    }

    /// Resolves a library macro (`USE` or top-level `eval_method`) from DB `MACRO\MACRO`
    /// or `external_libs` using the full OOP ISA dispatch chain.
    pub fn resolve_library_method(&self, name: &str) -> Option<(String, String)> {
        let candidates = oop_candidates(self.net, self.current_obj, name);
        self.resolve_library_method_from_candidates(&candidates)
    }

    fn resolve_library_method_from_candidates(
        &self,
        candidates: &[String],
    ) -> Option<(String, String)> {
        for cand in candidates {
            if let Some(body) = get_db_macro(self.net, cand) {
                return Some((cand.clone(), body));
            }
        }
        for cand in candidates {
            if let Some(body) = self.external_libs.get(cand) {
                return Some((cand.clone(), body.clone()));
            }
        }
        None
    }

    fn invoke_func(
        &mut self,
        expr: &Expr,
        pos: Vec<String>,
        named: BTreeMap<String, String>,
    ) -> MacroResult<String> {
        if self.frames.len() + self.use_depth >= self.max_depth {
            return Err(MacroError::DepthLimitExceeded(self.max_depth));
        }
        self.frames.push(Frame::new(pos, named));
        let res = self.eval_expr(expr);
        self.frames.pop();
        res
    }

    fn invoke_macro_template(
        &mut self,
        header_params: &[Arg],
        body: &Template,
        pos: Vec<String>,
        named: BTreeMap<String, String>,
    ) -> MacroResult<String> {
        if self.frames.len() + self.use_depth >= self.max_depth {
            return Err(MacroError::DepthLimitExceeded(self.max_depth));
        }
        self.frames.push(Frame::new(pos, named));
        let res = (|| {
            if !header_params.is_empty() {
                builtins::apply_param(self, header_params)?;
            }
            self.eval_template(body)
        })();
        self.frames.pop();
        res
    }

    pub fn eval_eager_args(
        &mut self,
        args: &[Arg],
    ) -> MacroResult<(Vec<String>, BTreeMap<String, String>)> {
        let mut pos = Vec::new();
        let mut named = BTreeMap::new();
        for arg in args {
            match arg {
                Arg::Positional(e) => pos.push(self.eval_expr(e)?),
                Arg::Named { name, value } => {
                    let v = self.eval_expr(value)?;
                    named.insert(name.clone(), v);
                }
            }
        }
        Ok((pos, named))
    }

    pub fn eval_index_steps(&mut self, args: &[Arg]) -> MacroResult<Vec<IndexStep>> {
        let mut steps = Vec::with_capacity(args.len());
        for arg in args {
            match arg {
                Arg::Positional(e) => {
                    let v = self.eval_expr(e)?;
                    steps.push(IndexStep::from_bare(&v));
                }
                Arg::Named { name, value } => {
                    let v = self.eval_expr(value)?;
                    if let Some(step) = IndexStep::from_named(name, v) {
                        steps.push(step);
                    }
                }
            }
        }
        Ok(steps)
    }

    /// Evaluates a loop body that uses `<#PORTION>` chunking (`abrisman.htm:2275-2320`).
    pub fn run_portion_loop(
        &mut self,
        items: Vec<LoopStepItem>,
        ret_expr: Option<Expr>,
        body: &Template,
    ) -> MacroResult<String> {
        if items.is_empty() {
            return Ok(String::new());
        }
        self.portion_stack.push(PortionStream {
            items,
            next_idx: 0,
            body_ret_expr: ret_expr,
        });
        let mut out = String::new();
        let res = (|| -> MacroResult<()> {
            loop {
                let (idx_before, total) = {
                    let st = self.portion_stack.last().unwrap();
                    (st.next_idx, st.items.len())
                };
                if idx_before >= total {
                    break;
                }
                self.tick()?;
                let chunk = self.eval_template(body)?;
                self.check_output_len(out.len() + chunk.len())?;
                out.push_str(&chunk);
                let idx_after = self.portion_stack.last().unwrap().next_idx;
                if idx_after == idx_before {
                    // Safety break if no PORTION consumed any item.
                    break;
                }
            }
            Ok(())
        })();
        self.portion_stack.pop();
        res?;
        Ok(out)
    }

    /// Executes a single `LoopStepItem` inside a saved DB/SCAN context and returns rendered text.
    pub fn run_with_loop_item<F>(
        &mut self,
        item: LoopStepItem,
        is_last: bool,
        f: F,
    ) -> MacroResult<String>
    where
        F: FnOnce(&mut Self) -> MacroResult<String>,
    {
        let saved_obj = self.current_obj;
        let saved_asp = self.current_aspect;
        let saved_owner = self.aspect_owner_obj;
        let saved_fc = self.fact_cursor.clone();
        let mut pushed_scan = false;

        match item {
            LoopStepItem::EmptyPad => {
                self.current_obj = None;
                self.aspect_owner_obj = None;
                self.fact_cursor = None;
            }
            LoopStepItem::Object {
                obj,
                aspect,
                fact_cursor,
            } => {
                self.current_obj = obj;
                self.aspect_owner_obj = None;
                if aspect.is_some() {
                    self.current_aspect = aspect;
                }
                self.fact_cursor = fact_cursor;
            }
            LoopStepItem::Aspect { obj, slot_id } => {
                self.current_obj = Some(slot_id);
                self.current_aspect = Some(slot_id);
                self.aspect_owner_obj = Some(obj);
                self.fact_cursor = None;
            }
            LoopStepItem::Scan {
                key,
                value,
                div,
                var_name,
                div_name,
            } => {
                if let Some(vn) = var_name {
                    self.frame_mut().locals.insert(vn, value.clone());
                }
                if let Some(dn) = div_name {
                    self.frame_mut().locals.insert(dn, div);
                }
                self.scan_stack.push(ScanFrame { key, value });
                pushed_scan = true;
            }
        }

        self.loop_stack.push(LoopMeta {
            is_last,
            break_hit: false,
        });
        let res = f(self);
        self.loop_stack.pop();
        if pushed_scan {
            self.scan_stack.pop();
        }
        self.current_obj = saved_obj;
        self.current_aspect = saved_asp;
        self.aspect_owner_obj = saved_owner;
        self.fact_cursor = saved_fc;
        res
    }
}

/// Computes the exact Abris 1 OOP method dispatch candidate list (`abrisman.htm:1549-1565`):
/// `Cla_Nam_Foo -> Cla_Foo -> Base1_Foo -> Super_Foo -> Base2_Foo -> ... -> Foo` (DFS over `ISA`).
pub fn oop_candidates(
    net: &Network,
    current_obj: Option<ObjectId>,
    method_name: &str,
) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(oid) = current_obj {
        if let Some(rec) = net.object(oid) {
            if let Some(cls) = net.class_def(rec.class_id) {
                if let Some(ref nam) = rec.name {
                    out.push(format!("{}_{}_{}", cls.name, nam, method_name));
                }
                let mut visited = HashSet::new();
                let mut class_chain = Vec::new();
                dfs_isa_classes(net, rec.class_id, &mut visited, &mut class_chain);
                for cname in class_chain {
                    out.push(format!("{cname}_{method_name}"));
                }
                let tobj_id = net.nucleo().tobj;
                if !visited.contains(&tobj_id) {
                    out.push(format!("TOBJ_{method_name}"));
                }
            }
        }
    }
    out.push(method_name.to_string());
    out
}

fn dfs_isa_classes(
    net: &Network,
    cid: ObjectId,
    visited: &mut HashSet<ObjectId>,
    out: &mut Vec<String>,
) {
    if !visited.insert(cid) {
        return;
    }
    if let Some(cdef) = net.class_def(cid) {
        out.push(cdef.name.clone());
        for &parent in &cdef.parents {
            dfs_isa_classes(net, parent, visited, out);
        }
    }
}

/// Parses an Abris object ID string (`"42"` or `"#42"` -> `Some(ObjectId(42))`, `"0"` or `""` -> `None`).
pub fn parse_obj_id(s: &str) -> Option<ObjectId> {
    let t = s.trim().strip_prefix('#').unwrap_or(s.trim());
    let n = t.parse::<u64>().ok()?;
    ObjectId::new(n)
}

/// Formats an optional `ObjectId` as an Abris ID string (`"0"` if missing for `OBJ`, or `""`).
pub fn format_obj_id_or_empty(id: Option<ObjectId>) -> String {
    id.map(|o| o.get().to_string()).unwrap_or_default()
}

/// Evaluates a generalized Abris comparison switch (`abrisman.htm:2192-2217`):
/// - 2 args: `cmp(a, b)` -> `" "` or `""`
/// - 3+ args: compares `a` sequentially with `args[1]`, `args[3]`, ...; on first match returns
///   the paired action `args[2]`, `args[4]`, ...; if unmatched and total args is even (>=4),
///   returns the final default action `args.last()`.
pub(crate) fn eval_comparison_switch<F>(
    rt: &mut Runtime<'_>,
    args: &[Arg],
    mut cmp: F,
) -> MacroResult<String>
where
    F: FnMut(&str, &str) -> bool,
{
    let pos: Vec<&Expr> = args
        .iter()
        .filter_map(|a| match a {
            Arg::Positional(e) => Some(e),
            Arg::Named { .. } => None,
        })
        .collect();
    if pos.len() < 2 {
        return Ok(String::new());
    }
    let lhs = rt.eval_expr(pos[0])?;
    if pos.len() == 2 {
        let rhs = rt.eval_expr(pos[1])?;
        return Ok(bool_str(cmp(&lhs, &rhs)));
    }
    let mut i = 1;
    while i + 1 < pos.len() {
        let pat = rt.eval_expr(pos[i])?;
        if cmp(&lhs, &pat) {
            return rt.eval_expr(pos[i + 1]);
        }
        i += 2;
    }
    if i < pos.len() {
        // Trailing default branch (even total arg count >= 4).
        return rt.eval_expr(pos[i]);
    }
    Ok(String::new())
}
