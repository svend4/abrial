//! Core Abris 1 language primitives: `MACRO`, `FUNC`, `PARAM`, `USE`, `MACNAME`,
//! variables/aggregates, control flow, `PORTION`, `BREAK`, `SCAN`/`KEY`/`VALUE`,
//! arithmetic, logic, comparisons, and string/mask operations (`abrisref.htm`).

use crate::aggregate::{
    apply_index_chain, apply_map_pseudo, bool_str, format_num, format_record_map, is_truthy,
    pack_value, parse_num, parse_record_map, split_lines, unpack_value, ABRIS_TRUE,
};
use crate::ast::{Arg, Expr, Template};
use crate::db_builtins;
use crate::parser::parse_template;
use crate::runtime::{
    eval_comparison_switch, CallableDef, LoopStepItem, MacroResult, MemFile, Runtime,
};
use std::collections::BTreeMap;

/// Dispatches a compound macro operator `<#OP args...> body [<#ELSE> else_body] <#/>`.
pub(crate) fn eval_compound(
    rt: &mut Runtime<'_>,
    op: &str,
    args: &[Arg],
    body: &Template,
    else_body: Option<&Template>,
) -> MacroResult<String> {
    match op {
        "XXX" => Ok(String::new()),
        "MACRO" => eval_macro_def(rt, args, body),
        "IF" => eval_if_compound(rt, args, body, else_body, false),
        "IFNOT" => eval_if_compound(rt, args, body, else_body, true),
        "FOR" => eval_for(rt, args, Some(body)),
        "WHILE" => eval_while(rt, args, Some(body)),
        "SCAN" => eval_scan(rt, args, Some(body)),
        "PORTION" => eval_portion(rt, args, body),
        "FORALLASP" => db_builtins::eval_for_aspects(rt, args, Some(body), false),
        "FORNEMPASP" => db_builtins::eval_for_aspects(rt, args, Some(body), true),
        "FOREACH" | "FORALLOBJ" => db_builtins::eval_foreach(rt, args, Some(body)),
        "FORASP" | "FORLINE" => db_builtins::eval_forasp(rt, args, Some(body)),
        "FORCLASSES" => db_builtins::eval_forclasses(rt, args, Some(body)),
        "FOROBJ" => db_builtins::eval_forobj(rt, args, Some(body)),
        "FORDB" => db_builtins::eval_fordb(rt, args, Some(body)),
        "HREF" => db_builtins::eval_href_compound(rt, args, body),
        _ => Ok(String::new()),
    }
}

/// Attempts to dispatch `name` as a built-in Abris 1 primitive.
/// Returns `Ok(Some(val))` if `name` is a built-in, or `Ok(None)` to continue dispatch.
pub(crate) fn try_eval_builtin(
    rt: &mut Runtime<'_>,
    name: &str,
    args: &[Arg],
) -> MacroResult<Option<String>> {
    let val = match name {
        // Comments & no-ops
        "REM" | "XXX" => String::new(),
        "BREAK" => {
            if let Some(meta) = rt.loop_stack.last_mut() {
                if meta.is_last {
                    meta.break_hit = true;
                }
            }
            String::new()
        }

        // Macro / Function system
        "FUNC" => eval_func_def(rt, args)?,
        "PARAM" => {
            apply_param(rt, args)?;
            String::new()
        }
        "USE" => eval_use(rt, args)?,
        "MACNAME" => rt.macname.clone(),

        // Variables, sequencing & aggregates
        "SET" | "TEXT" => rt.eval_unnamed_text_set(args)?,
        "DO" => eval_do(rt, args)?,
        "GLOB" => eval_glob(rt, args)?,
        "LOCALS" => {
            let steps = rt.eval_index_steps(args)?;
            let mut locals = std::mem::take(&mut rt.frame_mut().locals);
            let res = apply_map_pseudo(&mut locals, &steps);
            rt.frame_mut().locals = locals;
            res
        }
        "GLOBALS" => {
            let steps = rt.eval_index_steps(args)?;
            let mut globals = std::mem::take(&mut rt.globals);
            let res = apply_map_pseudo(&mut globals, &steps);
            rt.globals = globals;
            res
        }
        "ENV" => {
            let steps = rt.eval_index_steps(args)?;
            let mut env = std::mem::take(&mut rt.env);
            let res = apply_map_pseudo(&mut env, &steps);
            rt.env = env;
            res
        }
        "RESULT" => {
            let steps = rt.eval_index_steps(args)?;
            let mut buf = std::mem::take(&mut rt.result_buf);
            let (res, _) = apply_index_chain(&mut buf, &steps);
            rt.result_buf = buf;
            res
        }
        "ERROR" => {
            let steps = rt.eval_index_steps(args)?;
            let mut buf = std::mem::take(&mut rt.error_buf);
            let (res, _) = apply_index_chain(&mut buf, &steps);
            rt.error_buf = buf;
            res
        }
        "LIST" => eval_list(rt, args)?,
        "REC" => eval_rec(rt, args)?,
        "FILE" => eval_mem_file(rt, args)?,

        // Control flow (functional forms)
        "IF" => eval_if_func(rt, args, false)?,
        "IFNOT" => eval_if_func(rt, args, true)?,
        "COND" => eval_cond(rt, args)?,
        "FOR" => eval_for(rt, args, None)?,
        "WHILE" => eval_while(rt, args, None)?,
        "SCAN" => eval_scan(rt, args, None)?,
        "KEY" => rt
            .scan_stack
            .last()
            .map(|f| f.key.clone())
            .unwrap_or_default(),
        "VALUE" => eval_scan_value(rt, args)?,

        // Logic
        "AND" => eval_and(rt, args)?,
        "OR" => eval_or(rt, args)?,
        "NOT" => eval_not(rt, args)?,

        // Arithmetic
        "SUM" => eval_sum(rt, args)?,
        "ADD" => eval_add_var(rt, args)?,
        "SUB" => eval_sub(rt, args)?,
        "MUL" => eval_mul(rt, args)?,
        "DIV" => eval_div(rt, args)?,
        "NEG" => eval_neg(rt, args)?,

        // Numeric comparisons (generalized 2..N arg switch)
        "EQ" => {
            eval_comparison_switch(rt, args, |a, b| (parse_num(a) - parse_num(b)).abs() < 1e-12)?
        }
        "NE" => eval_comparison_switch(rt, args, |a, b| {
            (parse_num(a) - parse_num(b)).abs() >= 1e-12
        })?,
        "LT" => eval_comparison_switch(rt, args, |a, b| parse_num(a) < parse_num(b))?,
        "LE" => eval_comparison_switch(rt, args, |a, b| parse_num(a) <= parse_num(b))?,
        "GT" => eval_comparison_switch(rt, args, |a, b| parse_num(a) > parse_num(b))?,
        "GE" => eval_comparison_switch(rt, args, |a, b| parse_num(a) >= parse_num(b))?,

        // String comparisons (generalized 2..N arg switch)
        "IS" => eval_comparison_switch(rt, args, |a, b| a == b)?,
        "NI" => eval_comparison_switch(rt, args, |a, b| a != b)?,
        "BEF" => eval_comparison_switch(rt, args, |a, b| a < b)?,
        "AFT" => eval_comparison_switch(rt, args, |a, b| a > b)?,
        "NA" => eval_comparison_switch(rt, args, |a, b| a <= b)?,
        "NB" => eval_comparison_switch(rt, args, |a, b| a >= b)?,
        "COMP" => eval_comp(rt, args, false)?,
        "COMPIC" => eval_comp(rt, args, true)?,

        // String operations
        "APP" => eval_app_var(rt, args)?,
        "CAT" => eval_cat(rt, args)?,
        "LEN" => eval_len(rt, args)?,
        "FIND" => eval_find(rt, args)?,
        "SUBSTR" => eval_substr(rt, args)?,
        "ASLITERAL" => eval_asliteral(rt, args)?,
        "CONV" => eval_conv(rt, args)?,

        // Blocked host/Win32-only primitives (sandboxed safely)
        "EXEC" | "DIAL_ASK" | "DIAL_INFO" | "DIAL_INPUT" | "FILELOAD" | "FILESAVE"
        | "FILEAPPEND" | "FILEEXIST" | "PATH" | "DBASE" | "XBASE" | "OPEN" | "_OPEN" | "SAVE"
        | "_SAVE" | "NEW" | "_NEW" | "CLOSE" => {
            rt.warnings.push(format!(
                "primitive '{name}' is host/Win32-only and disabled in sandboxed mode"
            ));
            String::new()
        }

        // Delegate DB navigation, loops, presentation & mutations to `db_builtins`
        _ => return db_builtins::try_eval_db_builtin(rt, name, args),
    };
    Ok(Some(val))
}

// -----------------------------------------------------------------------------
// Macro & Function System (`MACRO`, `FUNC`, `PARAM`, `USE`)
// -----------------------------------------------------------------------------

fn eval_macro_def(rt: &mut Runtime<'_>, args: &[Arg], body: &Template) -> MacroResult<String> {
    let Some(first) = args.first() else {
        return Ok(String::new());
    };
    let name = match first {
        Arg::Positional(e) => rt.eval_expr(e)?,
        Arg::Named { name, .. } => name.clone(),
    };
    let name = name.trim().to_string();
    if name.is_empty() {
        return Ok(String::new());
    }
    let header_params = args[1..].to_vec();
    rt.frame_mut().defs.insert(
        name,
        CallableDef::Macro {
            header_params,
            body: body.clone(),
        },
    );
    Ok(String::new())
}

fn eval_func_def(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    for arg in args {
        if let Arg::Named { name, value } = arg {
            rt.frame_mut()
                .defs
                .insert(name.clone(), CallableDef::Func(value.clone()));
        }
    }
    Ok(String::new())
}

/// Applies `PARAM` semantics (`abrisref.htm` 2.84):
/// - Positional `PARAM a b` binds `a` to positional arg 1 and `b` to positional arg 2 if not already non-empty.
/// - Named `PARAM x=111 y=(OBJ)` sets default `x`/`y` only if local var `x`/`y` is absent or empty.
pub(crate) fn apply_param(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<()> {
    let mut pos_idx = 0usize;
    for arg in args {
        match arg {
            Arg::Positional(e) => {
                let var_name = match e {
                    Expr::Literal(s) => s.clone(),
                    other => rt.eval_expr(other)?,
                };
                let var_name = var_name.trim().to_string();
                if !var_name.is_empty() {
                    let already_set = rt
                        .frame()
                        .locals
                        .get(&var_name)
                        .is_some_and(|v| !v.is_empty());
                    if !already_set {
                        let pval = rt
                            .frame()
                            .positional
                            .get(pos_idx)
                            .cloned()
                            .unwrap_or_default();
                        rt.frame_mut().locals.insert(var_name, pval);
                    }
                }
                pos_idx += 1;
            }
            Arg::Named { name, value } => {
                let already_set = rt.frame().locals.get(name).is_some_and(|v| !v.is_empty());
                if !already_set {
                    let default_val = rt.eval_expr(value)?;
                    rt.frame_mut().locals.insert(name.clone(), default_val);
                }
            }
        }
    }
    Ok(())
}

/// `USE library-name` (`abrisref.htm` 2.101): loads library macro from DB `MACRO\MACRO` or
/// `external_libs` (using OOP ISA order) and evaluates it in the **current** call frame so its
/// `FUNC`/`MACRO` definitions remain visible after `USE` returns.
fn eval_use(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let Some(Arg::Positional(e)) = args.first() else {
        return Ok(String::new());
    };
    let lib_name = rt.eval_expr(e)?;
    let lib_name = lib_name.trim();
    if lib_name.is_empty() {
        return Ok(String::new());
    }
    let Some((_, src)) = rt.resolve_library_method(lib_name) else {
        return Ok(String::new());
    };
    let tpl = parse_template(&src)?;
    let out = rt.eval_template(&tpl)?;
    if out.is_empty() {
        Ok(lib_name.to_string())
    } else {
        Ok(out)
    }
}

// -----------------------------------------------------------------------------
// Variables, Sequencing & Aggregates (`DO`, `GLOB`, `LIST`, `REC`, `FILE`)
// -----------------------------------------------------------------------------

fn eval_do(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let mut last = String::new();
    for arg in args {
        if rt.is_break_active() {
            break;
        }
        match arg {
            Arg::Positional(e) => last = rt.eval_expr(e)?,
            Arg::Named { name, value } => {
                let v = rt.eval_expr(value)?;
                rt.frame_mut().locals.insert(name.clone(), v);
                last.clear();
            }
        }
    }
    Ok(last)
}

fn eval_glob(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    for arg in args {
        if let Arg::Named { name, value } = arg {
            let v = rt.eval_expr(value)?;
            rt.globals.insert(name.clone(), v);
        }
    }
    Ok(String::new())
}

fn eval_list(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let mut lines = Vec::new();
    for arg in args {
        match arg {
            Arg::Positional(e) => {
                let v = rt.eval_expr(e)?;
                lines.push(pack_value(&v));
            }
            Arg::Named { name, value } if name == "TEXT" => {
                let v = rt.eval_expr(value)?;
                for l in split_lines(&v) {
                    lines.push(l.to_string());
                }
            }
            Arg::Named { value, .. } => {
                let v = rt.eval_expr(value)?;
                lines.push(pack_value(&v));
            }
        }
    }
    Ok(lines.join("\n"))
}

fn eval_rec(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let mut map: BTreeMap<String, String> = BTreeMap::new();
    let mut i = 0;
    while i < args.len() {
        match &args[i] {
            Arg::Named { name, value } if name == "TEXT" || name == "REC" => {
                let v = rt.eval_expr(value)?;
                for (k, val) in parse_record_map(&v) {
                    map.insert(k, val);
                }
                i += 1;
            }
            Arg::Named { name, value } => {
                let v = rt.eval_expr(value)?;
                map.insert(name.clone(), pack_value(&v));
                i += 1;
            }
            Arg::Positional(k_expr) => {
                let k = rt.eval_expr(k_expr)?;
                let v = if let Some(Arg::Positional(v_expr)) = args.get(i + 1) {
                    i += 2;
                    rt.eval_expr(v_expr)?
                } else {
                    i += 1;
                    String::new()
                };
                map.insert(k, pack_value(&v));
            }
        }
    }
    Ok(format_record_map(&map))
}

/// Safe in-memory `FILE LIST=fid` / `FILE REC=fid` / `FILE NDX=fid` buffers (`abrisman.htm:2050-2062`).
fn eval_mem_file(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    if args.is_empty() {
        return Ok(String::new());
    }
    // Check creation/close operations first.
    if let Arg::Named { name, value } = &args[0] {
        let fid = rt.eval_expr(value)?;
        match name.as_str() {
            "LIST" => {
                rt.mem_files.insert(fid, MemFile::List(String::new()));
                return Ok(String::new());
            }
            "REC" | "NDX" => {
                rt.mem_files.insert(fid, MemFile::Rec(String::new()));
                return Ok(String::new());
            }
            "CLOSE" | "DEL" => {
                rt.mem_files.remove(&fid);
                return Ok(String::new());
            }
            _ => {
                rt.warnings.push(format!(
                    "FILE mode '{name}' requires host filesystem access and is disabled in sandbox"
                ));
                return Ok(String::new());
            }
        }
    }
    if let Arg::Positional(fid_expr) = &args[0] {
        let fid = rt.eval_expr(fid_expr)?;
        let steps = rt.eval_index_steps(&args[1..])?;
        if let Some(mf) = rt.mem_files.get_mut(&fid) {
            let buf = match mf {
                MemFile::List(s) | MemFile::Rec(s) => s,
            };
            let (res, _) = apply_index_chain(buf, &steps);
            return Ok(res);
        }
    }
    Ok(String::new())
}

// -----------------------------------------------------------------------------
// Control Flow & Loops (`IF`, `IFNOT`, `COND`, `FOR`, `WHILE`, `PORTION`)
// -----------------------------------------------------------------------------

fn eval_if_compound(
    rt: &mut Runtime<'_>,
    args: &[Arg],
    body: &Template,
    else_body: Option<&Template>,
    invert: bool,
) -> MacroResult<String> {
    let pos: Vec<&Expr> = positional_exprs(args);
    let cond_val = match pos.first() {
        Some(e) => rt.eval_expr(e)?,
        None => String::new(),
    };
    let take_then = if invert {
        !is_truthy(&cond_val)
    } else {
        is_truthy(&cond_val)
    };
    if take_then {
        let mut out = String::new();
        if let Some(e) = pos.get(1) {
            out.push_str(&rt.eval_expr(e)?);
        }
        out.push_str(&rt.eval_template(body)?);
        Ok(out)
    } else if let Some(eb) = else_body {
        rt.eval_template(eb)
    } else if let Some(e) = pos.get(2) {
        rt.eval_expr(e)
    } else {
        Ok(String::new())
    }
}

fn eval_if_func(rt: &mut Runtime<'_>, args: &[Arg], invert: bool) -> MacroResult<String> {
    let pos = positional_exprs(args);
    let cond_val = match pos.first() {
        Some(e) => rt.eval_expr(e)?,
        None => String::new(),
    };
    let take_then = if invert {
        !is_truthy(&cond_val)
    } else {
        is_truthy(&cond_val)
    };
    if take_then {
        match pos.get(1) {
            Some(e) => rt.eval_expr(e),
            None => Ok(String::new()),
        }
    } else {
        match pos.get(2) {
            Some(e) => rt.eval_expr(e),
            None => Ok(String::new()),
        }
    }
}

fn eval_cond(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let pos = positional_exprs(args);
    let mut i = 0;
    while i + 1 < pos.len() {
        let cond = rt.eval_expr(pos[i])?;
        if is_truthy(&cond) {
            return rt.eval_expr(pos[i + 1]);
        }
        i += 2;
    }
    if i < pos.len() {
        return rt.eval_expr(pos[i]);
    }
    Ok(String::new())
}

fn eval_for(
    rt: &mut Runtime<'_>,
    args: &[Arg],
    compound_body: Option<&Template>,
) -> MacroResult<String> {
    let pos = positional_exprs(args);
    let ret_named = find_named_arg(args, "RET");
    let mut out = String::new();
    if let Some(init) = pos.first() {
        let s = rt.eval_expr(init)?;
        rt.check_output_len(out.len() + s.len())?;
        out.push_str(&s);
    }
    let cond = pos.get(1).copied();
    let iter = pos.get(2).copied();
    let inline_body = ret_named.or_else(|| pos.get(3).copied());

    loop {
        rt.tick()?;
        let ok = match cond {
            Some(c) => is_truthy(&rt.eval_expr(c)?),
            None => false,
        };
        if !ok {
            break;
        }
        if let Some(b) = inline_body {
            let s = rt.eval_expr(b)?;
            rt.check_output_len(out.len() + s.len())?;
            out.push_str(&s);
        }
        if let Some(tpl) = compound_body {
            let s = rt.eval_template(tpl)?;
            rt.check_output_len(out.len() + s.len())?;
            out.push_str(&s);
        }
        if let Some(it) = iter {
            let _ = rt.eval_expr(it)?;
        }
    }
    Ok(out)
}

fn eval_while(
    rt: &mut Runtime<'_>,
    args: &[Arg],
    compound_body: Option<&Template>,
) -> MacroResult<String> {
    let pos = positional_exprs(args);
    let cond = pos.first().copied();
    let inline_body = find_named_arg(args, "RET").or_else(|| pos.get(1).copied());
    let mut out = String::new();

    loop {
        rt.tick()?;
        let ok = match cond {
            Some(c) => is_truthy(&rt.eval_expr(c)?),
            None => false,
        };
        if !ok {
            break;
        }
        if let Some(b) = inline_body {
            let s = rt.eval_expr(b)?;
            rt.check_output_len(out.len() + s.len())?;
            out.push_str(&s);
        }
        if let Some(tpl) = compound_body {
            let s = rt.eval_template(tpl)?;
            rt.check_output_len(out.len() + s.len())?;
            out.push_str(&s);
        }
    }
    Ok(out)
}

/// Evaluates `<#PORTION N> body <#/>` (`abrisman.htm:2275-2320`, `abrisref.htm` 2.86).
fn eval_portion(rt: &mut Runtime<'_>, args: &[Arg], body: &Template) -> MacroResult<String> {
    let count = positional_exprs(args)
        .first()
        .map(|e| rt.eval_expr(e))
        .transpose()?
        .map(|s| parse_num(&s).max(0.0) as usize)
        .unwrap_or(0);
    if count == 0 || rt.portion_stack.is_empty() {
        return Ok(String::new());
    }

    let nested = body.has_portion();
    let mut out = String::new();
    for slot_i in 0..count {
        rt.tick()?;
        if nested {
            let chunk = rt.eval_template(body)?;
            rt.check_output_len(out.len() + chunk.len())?;
            out.push_str(&chunk);
        } else {
            let (item, is_last, ret_expr) = {
                let st = rt.portion_stack.last_mut().unwrap();
                let item = if st.next_idx < st.items.len() {
                    let it = st.items[st.next_idx].clone();
                    st.next_idx += 1;
                    it
                } else {
                    LoopStepItem::EmptyPad
                };
                let is_last = st.next_idx >= st.items.len() && slot_i + 1 == count;
                (item, is_last, st.body_ret_expr.clone())
            };
            let chunk = rt.run_with_loop_item(item, is_last, |rt| {
                let mut part = String::new();
                if let Some(ref re) = ret_expr {
                    part.push_str(&rt.eval_expr(re)?);
                }
                part.push_str(&rt.eval_template(body)?);
                Ok(part)
            })?;
            rt.check_output_len(out.len() + chunk.len())?;
            out.push_str(&chunk);
        }
    }
    Ok(out)
}

// -----------------------------------------------------------------------------
// Text Scanner (`SCAN`, `KEY`, `VALUE`) (`abrisref.htm` 2.94, 2.59, 2.102)
// -----------------------------------------------------------------------------

fn eval_scan(
    rt: &mut Runtime<'_>,
    args: &[Arg],
    compound_body: Option<&Template>,
) -> MacroResult<String> {
    let mut text_expr: Option<&Expr> = None;
    let mut keyfile_expr: Option<&Expr> = None;
    let mut as_mode = "WORDS".to_string();
    let mut words_abc: Option<String> = None;
    let mut var_name: Option<String> = None;
    let mut div_name: Option<String> = None;
    let mut pos_start: usize = 1;
    let mut num_limit: Option<usize> = None;
    let mut by_step: usize = 1;
    let mut init_expr: Option<&Expr> = None;
    let mut from_expr: Option<&Expr> = None;
    let mut if_expr: Option<&Expr> = None;
    let mut iter_expr: Option<&Expr> = None;
    let mut while_expr: Option<&Expr> = None;
    let mut until_expr: Option<&Expr> = None;
    let mut ret_expr: Option<&Expr> = None;
    let mut positional: Vec<&Expr> = Vec::new();

    for arg in args {
        match arg {
            Arg::Positional(e) => positional.push(e),
            Arg::Named { name, value } => match name.as_str() {
                "TEXT" => text_expr = Some(value),
                "KEYFILE" | "FILELIST" | "FILE" => keyfile_expr = Some(value),
                "AS" => as_mode = rt.eval_expr(value)?.trim().to_ascii_uppercase(),
                "WORDSABC" => words_abc = Some(rt.eval_expr(value)?),
                "VAR" => {
                    let s = rt.eval_expr(value)?;
                    if !s.is_empty() {
                        var_name = Some(s);
                    }
                }
                "DIV" => {
                    let s = rt.eval_expr(value)?;
                    if !s.is_empty() {
                        div_name = Some(s);
                    }
                }
                "POS" => pos_start = (parse_num(&rt.eval_expr(value)?) as isize).max(1) as usize,
                "NUM" => {
                    let n = parse_num(&rt.eval_expr(value)?).max(0.0) as usize;
                    num_limit = Some(n);
                }
                "BY" => by_step = (parse_num(&rt.eval_expr(value)?) as isize).max(1) as usize,
                "INIT" => init_expr = Some(value),
                "FROM" => from_expr = Some(value),
                "IF" => if_expr = Some(value),
                "ITER" => iter_expr = Some(value),
                "WHILE" => while_expr = Some(value),
                "UNTIL" => until_expr = Some(value),
                "RET" => ret_expr = Some(value),
                _ => {}
            },
        }
    }

    // Resolve source text & optional trailing inline body.
    let source = if let Some(te) = text_expr {
        if ret_expr.is_none() && !positional.is_empty() {
            ret_expr = positional.last().copied();
        }
        rt.eval_expr(te)?
    } else if let Some(kf) = keyfile_expr {
        let fid = rt.eval_expr(kf)?;
        if ret_expr.is_none() && !positional.is_empty() {
            ret_expr = positional.last().copied();
        }
        if as_mode == "WORDS" {
            as_mode = "REC".to_string();
        }
        match rt.mem_files.get(&fid) {
            Some(MemFile::List(s) | MemFile::Rec(s)) => s.clone(),
            None => String::new(),
        }
    } else if let Some(first) = positional.first() {
        if ret_expr.is_none() && positional.len() >= 2 {
            ret_expr = positional.last().copied();
        }
        rt.eval_expr(first)?
    } else {
        String::new()
    };

    // Tokenize source according to `AS=` mode (`abrisref.htm:4718-4750`).
    let raw_items: Vec<(String, String, String)> = match as_mode.as_str() {
        "CHARS" => source
            .chars()
            .map(|c| (String::new(), c.to_string(), String::new()))
            .collect(),
        "LINES" => split_lines(&source)
            .into_iter()
            .map(|l| (String::new(), l.to_string(), String::new()))
            .collect(),
        "LIST" => split_lines(&source)
            .into_iter()
            .map(|l| (String::new(), unpack_value(l), String::new()))
            .collect(),
        "REC" => parse_record_map(&source)
            .into_iter()
            .map(|(k, v)| (k, unpack_value(&v), String::new()))
            .collect(),
        "NAMES" => parse_record_map(&source)
            .into_iter()
            .map(|(k, v)| (k, v, String::new()))
            .collect(),
        _ => scan_words(&source, words_abc.as_deref()),
    };

    let mut out = String::new();
    if let Some(ie) = init_expr {
        let s = rt.eval_expr(ie)?;
        rt.check_output_len(out.len() + s.len())?;
        out.push_str(&s);
    }

    // Slice by POS (1-based), BY, and NUM.
    let mut selected: Vec<(String, String, String)> = Vec::new();
    let start_0 = pos_start.saturating_sub(1);
    let mut idx = start_0;
    while idx < raw_items.len() {
        if let Some(max_n) = num_limit {
            if selected.len() >= max_n {
                break;
            }
        }
        selected.push(raw_items[idx].clone());
        idx += by_step;
    }

    // If compound body uses `<#PORTION>`, hand off to the portion runner.
    if let Some(tpl) = compound_body {
        if tpl.has_portion() {
            let items = selected
                .into_iter()
                .map(|(k, v, d)| LoopStepItem::Scan {
                    key: k,
                    value: v,
                    div: d,
                    var_name: var_name.clone(),
                    div_name: div_name.clone(),
                })
                .collect();
            let part = rt.run_portion_loop(items, ret_expr.cloned(), tpl)?;
            rt.check_output_len(out.len() + part.len())?;
            out.push_str(&part);
            return Ok(out);
        }
    }

    let total = selected.len();
    let mut from_active = from_expr.is_none();
    for (step_i, (k, v, d)) in selected.into_iter().enumerate() {
        rt.tick()?;
        let is_last = step_i + 1 == total;
        let item = LoopStepItem::Scan {
            key: k,
            value: v,
            div: d,
            var_name: var_name.clone(),
            div_name: div_name.clone(),
        };

        let mut stop_loop = false;
        let step_out = rt.run_with_loop_item(item, is_last, |rt| {
            if !from_active {
                if let Some(fe) = from_expr {
                    if is_truthy(&rt.eval_expr(fe)?) {
                        from_active = true;
                    } else {
                        return Ok(String::new());
                    }
                }
            }
            if let Some(we) = while_expr {
                if !is_truthy(&rt.eval_expr(we)?) {
                    stop_loop = true;
                    return Ok(String::new());
                }
            }
            if let Some(ife) = if_expr {
                if !is_truthy(&rt.eval_expr(ife)?) {
                    return Ok(String::new());
                }
            }

            let mut part = String::new();
            if let Some(re) = ret_expr {
                part.push_str(&rt.eval_expr(re)?);
            }
            if let Some(tpl) = compound_body {
                if !rt.is_break_active() {
                    part.push_str(&rt.eval_template(tpl)?);
                }
            }
            if let Some(ite) = iter_expr {
                let _ = rt.eval_expr(ite)?;
            }
            if let Some(ue) = until_expr {
                if is_truthy(&rt.eval_expr(ue)?) {
                    stop_loop = true;
                }
            }
            Ok(part)
        })?;

        rt.check_output_len(out.len() + step_out.len())?;
        out.push_str(&step_out);
        if stop_loop {
            break;
        }
    }

    Ok(out)
}

fn scan_words(source: &str, alphabet: Option<&str>) -> Vec<(String, String, String)> {
    let is_word = |c: char| -> bool {
        if let Some(abc) = alphabet {
            abc.contains(c)
        } else {
            c.is_alphanumeric() || c == '_'
        }
    };
    let mut out = Vec::new();
    let mut chars = source.chars().peekable();
    while chars.peek().is_some() {
        let mut div = String::new();
        while let Some(&c) = chars.peek() {
            if is_word(c) {
                break;
            }
            div.push(c);
            chars.next();
        }
        let mut word = String::new();
        while let Some(&c) = chars.peek() {
            if !is_word(c) {
                break;
            }
            word.push(c);
            chars.next();
        }
        if !word.is_empty() {
            out.push((String::new(), word, div));
        }
    }
    out
}

fn eval_scan_value(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let steps = rt.eval_index_steps(args)?;
    let Some(frame) = rt.scan_stack.last_mut() else {
        return Ok(String::new());
    };
    let (res, _) = apply_index_chain(&mut frame.value, &steps);
    Ok(res)
}

// -----------------------------------------------------------------------------
// Logic & Arithmetic (`AND`, `OR`, `NOT`, `SUM`, `ADD`, `SUB`, `MUL`, `DIV`, `NEG`)
// -----------------------------------------------------------------------------

fn eval_and(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let pos = positional_exprs(args);
    if pos.is_empty() {
        return Ok(String::new());
    }
    let mut last = String::new();
    for e in pos {
        let v = rt.eval_expr(e)?;
        if !is_truthy(&v) {
            return Ok(String::new());
        }
        last = v;
    }
    Ok(last)
}

fn eval_or(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    for e in positional_exprs(args) {
        let v = rt.eval_expr(e)?;
        if is_truthy(&v) {
            return Ok(v);
        }
    }
    Ok(String::new())
}

fn eval_not(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let val = match positional_exprs(args).first() {
        Some(e) => rt.eval_expr(e)?,
        None => String::new(),
    };
    Ok(bool_str(!is_truthy(&val)))
}

fn eval_sum(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let mut total = 0.0f64;
    for e in positional_exprs(args) {
        total += parse_num(&rt.eval_expr(e)?);
    }
    Ok(format_num(total))
}

fn eval_add_var(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let pos = positional_exprs(args);
    if pos.len() < 2 {
        return Ok(String::new());
    }
    let var_name = match pos[0] {
        Expr::Literal(s) => s.clone(),
        other => rt.eval_expr(other)?,
    };
    let delta = parse_num(&rt.eval_expr(pos[1])?);
    let cur = rt
        .frame()
        .locals
        .get(&var_name)
        .map(|s| parse_num(s))
        .unwrap_or(0.0);
    rt.frame_mut()
        .locals
        .insert(var_name, format_num(cur + delta));
    Ok(String::new())
}

fn eval_sub(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let pos = positional_exprs(args);
    if pos.is_empty() {
        return Ok("0".to_string());
    }
    let mut acc = parse_num(&rt.eval_expr(pos[0])?);
    for e in &pos[1..] {
        acc -= parse_num(&rt.eval_expr(e)?);
    }
    Ok(format_num(acc))
}

fn eval_mul(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let pos = positional_exprs(args);
    if pos.is_empty() {
        return Ok("1".to_string());
    }
    let mut acc = 1.0f64;
    for e in pos {
        acc *= parse_num(&rt.eval_expr(e)?);
    }
    Ok(format_num(acc))
}

fn eval_div(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let pos = positional_exprs(args);
    if pos.len() < 2 {
        return Ok(String::new());
    }
    let a = parse_num(&rt.eval_expr(pos[0])?);
    let b = parse_num(&rt.eval_expr(pos[1])?);
    if b == 0.0 {
        Ok(String::new())
    } else {
        Ok(format_num(a / b))
    }
}

fn eval_neg(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let v = match positional_exprs(args).first() {
        Some(e) => parse_num(&rt.eval_expr(e)?),
        None => 0.0,
    };
    Ok(format_num(-v))
}

// -----------------------------------------------------------------------------
// Strings, Comparisons & Conversions (`COMP`, `APP`, `CAT`, `LEN`, `FIND`, `SUBSTR`, `CONV`)
// -----------------------------------------------------------------------------

fn eval_comp(rt: &mut Runtime<'_>, args: &[Arg], ignore_case: bool) -> MacroResult<String> {
    let pos = positional_exprs(args);
    if pos.is_empty() {
        return Ok("0".to_string());
    }
    if pos.len() == 1 {
        return Ok("1".to_string());
    }
    let a = rt.eval_expr(pos[0])?;
    let b = rt.eval_expr(pos[1])?;
    let ord = if ignore_case {
        a.to_lowercase().cmp(&b.to_lowercase())
    } else {
        a.cmp(&b)
    };
    Ok(match ord {
        std::cmp::Ordering::Less => "-1",
        std::cmp::Ordering::Equal => "0",
        std::cmp::Ordering::Greater => "1",
    }
    .to_string())
}

fn eval_app_var(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let pos = positional_exprs(args);
    if pos.len() < 2 {
        return Ok(String::new());
    }
    let var_name = match pos[0] {
        Expr::Literal(s) => s.clone(),
        other => rt.eval_expr(other)?,
    };
    let suffix = rt.eval_expr(pos[1])?;
    let entry = rt.frame_mut().locals.entry(var_name).or_default();
    entry.push_str(&suffix);
    Ok(String::new())
}

fn eval_cat(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let mut out = String::new();
    for e in positional_exprs(args) {
        let v = rt.eval_expr(e)?;
        let flat = v.replace("\r\n", " ").replace('\n', " ");
        rt.check_output_len(out.len() + flat.len())?;
        out.push_str(&flat);
    }
    Ok(out)
}

fn eval_len(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let s = match positional_exprs(args).first() {
        Some(e) => rt.eval_expr(e)?,
        None => String::new(),
    };
    Ok(s.chars().count().to_string())
}

fn eval_find(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let pos = positional_exprs(args);
    if pos.len() < 2 {
        return Ok("0".to_string());
    }
    let hay = rt.eval_expr(pos[0])?;
    let needle = rt.eval_expr(pos[1])?;
    if needle.is_empty() {
        return Ok("0".to_string());
    }
    let start_1 = pos
        .get(2)
        .map(|e| rt.eval_expr(e))
        .transpose()?
        .map(|s| (parse_num(&s) as isize).max(1) as usize)
        .unwrap_or(1);
    let hay_chars: Vec<char> = hay.chars().collect();
    let needle_chars: Vec<char> = needle.chars().collect();
    let start_0 = start_1.saturating_sub(1);
    if start_0 + needle_chars.len() > hay_chars.len() {
        return Ok("0".to_string());
    }
    for i in start_0..=(hay_chars.len() - needle_chars.len()) {
        if hay_chars[i..i + needle_chars.len()] == needle_chars[..] {
            return Ok((i + 1).to_string());
        }
    }
    Ok("0".to_string())
}

fn eval_substr(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let pos = positional_exprs(args);
    if pos.len() < 2 {
        return Ok(String::new());
    }
    let s = rt.eval_expr(pos[0])?;
    let start_1 = parse_num(&rt.eval_expr(pos[1])?) as isize;
    let chars: Vec<char> = s.chars().collect();
    if start_1 <= 0 || (start_1 as usize) > chars.len() {
        return Ok(String::new());
    }
    let start_0 = (start_1 - 1) as usize;
    let len = match pos.get(2) {
        Some(e) => parse_num(&rt.eval_expr(e)?).max(0.0) as usize,
        None => chars.len() - start_0,
    };
    let end = (start_0 + len).min(chars.len());
    Ok(chars[start_0..end].iter().collect())
}

fn eval_asliteral(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let s = match positional_exprs(args).first() {
        Some(e) => rt.eval_expr(e)?,
        None => String::new(),
    };
    let mut out = String::with_capacity(s.len() + 2);
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\'' => out.push_str("\\'"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    Ok(out)
}

fn eval_conv(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let mut mask: Option<String> = None;
    let mut op: Option<(String, String)> = None;
    for arg in args {
        if let Arg::Named { name, value } = arg {
            let v = rt.eval_expr(value)?;
            if name == "MASK" {
                mask = Some(v);
            } else {
                op = Some((name.clone(), v));
            }
        }
    }
    let Some((mode, text)) = op else {
        return Ok(String::new());
    };
    Ok(match mode.as_str() {
        "UPP" => text.to_uppercase(),
        "LOW" => text.to_lowercase(),
        "SORT" => {
            let mut set: std::collections::BTreeSet<String> =
                split_lines(&text).into_iter().map(str::to_string).collect();
            let lines: Vec<String> = std::mem::take(&mut set).into_iter().collect();
            lines.join("\n")
        }
        "ARRANGE" => format_record_map(&parse_record_map(&text)),
        "ENCODE" => split_lines(&text)
            .into_iter()
            .map(url_encode_line)
            .collect::<Vec<_>>()
            .join("\n"),
        "DECODE" => split_lines(&text)
            .into_iter()
            .map(url_decode_line)
            .collect::<Vec<_>>()
            .join("\n"),
        "NAMECHK" => split_lines(&text)
            .into_iter()
            .filter(|l| {
                let t = l.trim();
                !t.is_empty() && !t.contains(':') && !t.contains('(') && !t.contains(')')
            })
            .collect::<Vec<_>>()
            .join("\n"),
        "IDCHK" => split_lines(&text)
            .into_iter()
            .filter(|l| {
                let mut cs = l.chars();
                match cs.next() {
                    Some(c) if c.is_ascii_alphabetic() || c == '_' => {
                        cs.all(|x| x.is_ascii_alphanumeric() || x == '_')
                    }
                    _ => false,
                }
            })
            .collect::<Vec<_>>()
            .join("\n"),
        "NAMEVER" => split_lines(&text)
            .into_iter()
            .map(|l| {
                l.chars()
                    .map(|c| {
                        if c.is_alphanumeric() || c == '_' || c == '-' {
                            c
                        } else {
                            '_'
                        }
                    })
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n"),
        "MATCH" => {
            let Some(m) = mask else {
                return Ok(String::new());
            };
            split_lines(&text)
                .into_iter()
                .filter(|l| glob_match_ci(&m, l))
                .collect::<Vec<_>>()
                .join("\n")
        }
        "W2D" | "D2W" => text,
        _ => String::new(),
    })
}

pub(crate) fn url_encode_line(s: &str) -> String {
    let mut out = String::new();
    for b in s.as_bytes() {
        if b.is_ascii_alphanumeric() {
            out.push(*b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn url_decode_line(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(v) = u8::from_str_radix(hex, 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Case-insensitive Abris glob matcher supporting `*`, `?`, `[a-z]`, `[!a-z]` (`abrisref.htm:1105-1125`).
pub(crate) fn glob_match_ci(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    glob_rec(&p, &t)
}

fn glob_rec(p: &[char], t: &[char]) -> bool {
    if p.is_empty() {
        return t.is_empty();
    }
    match p[0] {
        '*' => {
            for i in 0..=t.len() {
                if glob_rec(&p[1..], &t[i..]) {
                    return true;
                }
            }
            false
        }
        '?' => !t.is_empty() && glob_rec(&p[1..], &t[1..]),
        '[' => {
            if t.is_empty() {
                return false;
            }
            let Some(close) = p[1..].iter().position(|&c| c == ']').map(|i| i + 1) else {
                return p[0] == t[0] && glob_rec(&p[1..], &t[1..]);
            };
            let inner = &p[1..close];
            let (neg, chars) = if inner.first() == Some(&'!') {
                (true, &inner[1..])
            } else {
                (false, inner)
            };
            let ch = t[0];
            let mut matched = false;
            let mut i = 0;
            while i < chars.len() {
                if i + 2 < chars.len() && chars[i + 1] == '-' {
                    if ch >= chars[i] && ch <= chars[i + 2] {
                        matched = true;
                        break;
                    }
                    i += 3;
                } else {
                    if ch == chars[i] {
                        matched = true;
                        break;
                    }
                    i += 1;
                }
            }
            if neg {
                matched = !matched;
            }
            matched && glob_rec(&p[close + 1..], &t[1..])
        }
        c => !t.is_empty() && c == t[0] && glob_rec(&p[1..], &t[1..]),
    }
}

pub(crate) fn positional_exprs(args: &[Arg]) -> Vec<&Expr> {
    args.iter()
        .filter_map(|a| match a {
            Arg::Positional(e) => Some(e),
            Arg::Named { .. } => None,
        })
        .collect()
}

pub(crate) fn find_named_arg<'a>(args: &'a [Arg], key: &str) -> Option<&'a Expr> {
    args.iter().find_map(|a| match a {
        Arg::Named { name, value } if name == key => Some(value),
        _ => None,
    })
}

pub(crate) fn ok_true() -> String {
    ABRIS_TRUE.to_string()
}
