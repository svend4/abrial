//! Abris 1 database navigation, loop, presentation, and mutation primitives (`abrisref.htm`).

use crate::aggregate::{bool_str, is_truthy, parse_num};
use crate::ast::{Arg, Expr, Template};
use crate::builtins::{
    filter_portion_items, find_named_arg, ok_true, positional_exprs, url_encode_line,
};
use crate::runtime::{parse_obj_id, FactCursor, LoopStepItem, MacroResult, Runtime};
use abrial_core::{
    export_ddl_scoped, load_ddl, AspectType, Categ, ExportScope, FactId, LinkDef, LinkType,
    Network, ObjectId, Value,
};

/// Attempts to dispatch `name` as a DB navigation, presentation, or mutation primitive.
pub(crate) fn try_eval_db_builtin(
    rt: &mut Runtime<'_>,
    name: &str,
    args: &[Arg],
) -> MacroResult<Option<String>> {
    let val = match name {
        // Inspection & Navigation
        "OBJ" => eval_obj(rt, args)?,
        "NAME" => eval_name(rt, args)?,
        "CLASS" => eval_class(rt, args)?,
        "ASPID" => eval_aspid(rt, args)?,
        "ASPSIZE" => eval_aspsize(rt, args)?,
        "EMPTY" => eval_empty(rt, args, true)?,
        "NEMPTY" => eval_empty(rt, args, false)?,
        "AT" => eval_at(rt, args)?,
        "ON" => eval_on(rt, args)?,
        "FOROBJ" => eval_forobj(rt, args, None)?,
        "FORDB" => eval_fordb(rt, args, None)?,
        "FORALLASP" => eval_for_aspects(rt, args, None, false)?,
        "FORNEMPASP" => eval_for_aspects(rt, args, None, true)?,
        "FOREACH" | "FORALLOBJ" => eval_foreach(rt, args, None)?,
        "FORASP" | "FORLINE" => eval_forasp(rt, args, None)?,
        "FORCLASSES" => eval_forclasses(rt, args, None)?,
        "CODE" => eval_code(rt, args)?,

        // Presentation & Links
        "ASP" => eval_asp(rt, args)?,
        "ASPECT" => eval_aspect_render(rt, args)?,
        "OBJFORM" => eval_objform(rt, args)?,
        "REFER" => eval_refer(rt, args)?,
        "URL" | "_HREF" => eval_url(rt, args)?,
        "ROOTREF" => eval_rootref(rt, args)?,

        // Database Mutations (require `allow_mutations: true`)
        "_NITM" => eval_mut_nitm(rt, args)?,
        "_LINK" => eval_mut_link(rt, args)?,
        "_BLNK" => eval_mut_blnk(rt, args)?,
        "_DELK" => eval_mut_delk(rt, args)?,
        "_DELA" => eval_mut_dela(rt, args)?,
        "_DELI" => eval_mut_deli(rt, args)?,
        "_EDIT" => eval_mut_edit(rt, args)?,
        "_TEXT" => eval_mut_text(rt, args)?,
        "_SWAP" => eval_mut_swap(rt, args)?,
        "RENAME" => eval_mut_rename(rt, args)?,
        "MOVE" => eval_mut_move(rt, args)?,
        "_LOAD" | "LOAD" => eval_mut_load(rt, args)?,

        _ => return Ok(None),
    };
    Ok(Some(val))
}

// -----------------------------------------------------------------------------
// Shared DB Lookup Helpers
// -----------------------------------------------------------------------------

fn find_object_by_name_class(net: &Network, name: &str, class_name: &str) -> Option<ObjectId> {
    let n = name.trim();
    let c = class_name.trim();
    if n.is_empty() || c.is_empty() {
        return None;
    }
    if c == "CLASS" {
        return net.class_id(n);
    }
    if c == "LINK" {
        return net.link_id(n);
    }
    if c == "SLOT" {
        return resolve_aspect_by_name(net, None, n).map(|(_, _, sid)| sid);
    }
    let cid = net.class_id(c)?;
    if let Some(oid) = net.find_item(cid, n) {
        return Some(oid);
    }
    // Check local path syntax `Parent\Child` if present.
    if n.contains('\\') {
        for obj in net.objects() {
            if net.is_subclass_of(obj.class_id, cid) && net.display_object(obj.id) == n {
                return Some(obj.id);
            }
        }
    }
    None
}

/// Resolves an aspect specifier (`A=slot_id`, `AN="Link\Slot"` or `"Slot"`, or current aspect).
pub(crate) fn resolve_aspect_spec(
    net: &Network,
    current_obj: Option<ObjectId>,
    a_id: Option<&str>,
    an_str: Option<&str>,
    current_aspect: Option<ObjectId>,
) -> Option<(ObjectId, usize, ObjectId)> {
    if let Some(a) = a_id {
        if let Some(sid) = parse_obj_id(a) {
            return locate_slot_by_id(net, sid);
        }
    }
    if let Some(an) = an_str {
        let t = an.trim();
        if !t.is_empty() {
            if let Some(found) = resolve_aspect_by_name(net, current_obj, t) {
                return Some(found);
            }
            if let Some(sid) = parse_obj_id(t) {
                return locate_slot_by_id(net, sid);
            }
            return None;
        }
    }
    current_aspect.and_then(|sid| locate_slot_by_id(net, sid))
}

fn locate_slot_by_id(net: &Network, slot_id: ObjectId) -> Option<(ObjectId, usize, ObjectId)> {
    for ldef in net.links() {
        for asp in &ldef.aspects {
            if asp.id == slot_id {
                return Some((ldef.id, asp.index, asp.id));
            }
        }
    }
    None
}

fn resolve_aspect_by_name(
    net: &Network,
    current_obj: Option<ObjectId>,
    spec: &str,
) -> Option<(ObjectId, usize, ObjectId)> {
    // Support both `Link\Aspect` and `Link/Aspect` (`abrisref.htm:5650`).
    let split = spec.split_once('\\').or_else(|| spec.split_once('/'));
    if let Some((link_name, asp_name)) = split {
        let lid = net.link_id(link_name.trim())?;
        let ldef = net.link_def(lid)?;
        let idx = ldef.aspect_index(asp_name.trim())?;
        return Some((lid, idx, ldef.aspects[idx].id));
    }

    // Short name: prefer aspects applicable to `current_obj`, then unique match across links.
    let obj_cls = current_obj
        .and_then(|oid| net.object(oid))
        .map(|o| o.class_id);
    if let Some(cid) = obj_cls {
        for ldef in net.links() {
            for asp in &ldef.aspects {
                if asp.name == spec && net.is_subclass_of(cid, asp.form.domain_class) {
                    return Some((ldef.id, asp.index, asp.id));
                }
            }
        }
        // Fallback: `spec` is a link name with one matching aspect for `current_obj`.
        if let Some(lid) = net.link_id(spec) {
            if let Some(ldef) = net.link_def(lid) {
                for asp in &ldef.aspects {
                    if net.is_subclass_of(cid, asp.form.domain_class) {
                        return Some((lid, asp.index, asp.id));
                    }
                }
            }
        }
    }

    for ldef in net.links() {
        if let Some(idx) = ldef.aspect_index(spec) {
            return Some((ldef.id, idx, ldef.aspects[idx].id));
        }
    }
    if let Some(lid) = net.link_id(spec) {
        if let Some(ldef) = net.link_def(lid) {
            if let Some(first) = ldef.aspects.first() {
                return Some((lid, 0, first.id));
            }
        }
    }
    None
}

/// Picks the default opposite/target aspect index for `FOREACH`/`AT`/`ASP`:
/// - Binary links: `1 - src_idx`.
/// - 3-ary `GENLK` naming links (`NAME`, `ANAME`, `VNAME`, `RVARS`, where aspect 1 is `[STR]` Target):
///   from aspect 0 → aspect 2 (the named object, NOT the `[STR]` name!), matching
///   `<#FOREACH "NAME\ITEMS" O=(OBJ Person CLASS)>` in `abrisman.htm:1865, 2295`.
fn default_target_aspect_idx(ldef: &LinkDef, src_idx: usize) -> Option<usize> {
    if ldef.arity() < 2 {
        return None;
    }
    if ldef.arity() == 2 {
        return Some(1 - src_idx);
    }
    if ldef.arity() == 3 && src_idx == 0 && ldef.aspects[1].form.aspect_type == AspectType::Target {
        return Some(2);
    }
    (0..ldef.arity()).find(|&i| i != src_idx)
}

fn resolve_target_aspect_idx(
    ldef: &LinkDef,
    src_idx: usize,
    to_spec: Option<&str>,
) -> Option<usize> {
    if let Some(to) = to_spec {
        let t = to.trim();
        if !t.is_empty() {
            let asp_name = t
                .split_once('\\')
                .or_else(|| t.split_once('/'))
                .map(|(_, a)| a.trim())
                .unwrap_or(t);
            return ldef.aspect_index(asp_name);
        }
    }
    default_target_aspect_idx(ldef, src_idx)
}

/// Effective navigation object when no explicit `O=`/`N=`+`C=` is provided:
/// inside `FORALLASP`/`FORNEMPASP`, `current_obj` is the `SLOT` (so `(NAME)` returns slot name),
/// while `aspect_owner_obj` holds the entity whose links should be traversed!
fn effective_nav_object(rt: &Runtime<'_>, link_id: ObjectId, src_idx: usize) -> Option<ObjectId> {
    if let (Some(owner), Some(cur), Some(cur_asp)) =
        (rt.aspect_owner_obj, rt.current_obj, rt.current_aspect)
    {
        if cur == cur_asp {
            if let Some(ldef) = rt.net.link_def(link_id) {
                if let Some(asp) = ldef.aspects.get(src_idx) {
                    let owner_matches = rt
                        .net
                        .object(owner)
                        .is_some_and(|o| rt.net.is_subclass_of(o.class_id, asp.form.domain_class));
                    let slot_matches = rt
                        .net
                        .object(cur)
                        .is_some_and(|o| rt.net.is_subclass_of(o.class_id, asp.form.domain_class));
                    if owner_matches && !slot_matches {
                        return Some(owner);
                    }
                }
            }
        }
    }
    rt.current_obj
}

fn format_object_display(net: &Network, oid: ObjectId) -> String {
    let Some(rec) = net.object(oid) else {
        return String::new();
    };
    if let Some(ref val) = rec.value {
        return val.to_abrial_string();
    }
    if rec.class_id == net.nucleo().slot {
        return net.display_object(oid);
    }
    if let Some(ref name) = rec.name {
        return name.clone();
    }
    format!("#{}", oid.get())
}

// -----------------------------------------------------------------------------
// Inspection Primitives (`OBJ`, `NAME`, `CLASS`, `ASPID`, `ASPSIZE`, `EMPTY`, `NEMPTY`, `AT`)
// -----------------------------------------------------------------------------

fn eval_obj(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    if args.is_empty() {
        return Ok(rt
            .current_obj
            .map(|o| o.get().to_string())
            .unwrap_or_else(|| "0".to_string()));
    }
    if let Some(o_expr) = find_named_arg(args, "O") {
        let v = rt.eval_expr(o_expr)?;
        if let Some(oid) = parse_obj_id(&v) {
            if rt.net.object(oid).is_some() {
                return Ok(oid.get().to_string());
            }
        }
        return Ok("0".to_string());
    }
    let pos = positional_exprs(args);
    let n = match find_named_arg(args, "N").or_else(|| pos.first().copied()) {
        Some(e) => rt.eval_expr(e)?,
        None => {
            return Ok(rt
                .current_obj
                .map(|o| o.get().to_string())
                .unwrap_or_else(|| "0".to_string()))
        }
    };
    let c = match find_named_arg(args, "C").or_else(|| pos.get(1).copied()) {
        Some(e) => rt.eval_expr(e)?,
        None => return Ok("0".to_string()),
    };
    Ok(find_object_by_name_class(rt.net, &n, &c)
        .map(|o| o.get().to_string())
        .unwrap_or_else(|| "0".to_string()))
}

fn eval_name(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let oid = if let Some(e) =
        find_named_arg(args, "O").or_else(|| positional_exprs(args).first().copied())
    {
        let s = rt.eval_expr(e)?;
        parse_obj_id(&s)
    } else {
        rt.current_obj
    };
    Ok(oid
        .map(|id| format_object_display(rt.net, id))
        .unwrap_or_default())
}

fn eval_class(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let oid = resolve_obj_arg(rt, args, 0)?;
    Ok(oid
        .and_then(|id| rt.net.object(id))
        .map(|o| o.class_id.get().to_string())
        .unwrap_or_default())
}

fn eval_aspid(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let an = match find_named_arg(args, "AN").or_else(|| positional_exprs(args).first().copied()) {
        Some(e) => Some(rt.eval_expr(e)?),
        None => None,
    };
    Ok(resolve_aspect_spec(
        rt.net,
        rt.current_obj,
        None,
        an.as_deref(),
        rt.current_aspect,
    )
    .map(|(_, _, sid)| sid.get().to_string())
    .unwrap_or_default())
}

fn eval_aspsize(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let (oid, lid, src_idx) = match resolve_aspect_and_obj(rt, args, true)? {
        Some(v) => v,
        None => return Ok("0".to_string()),
    };
    let count = count_aspect_entries(rt.net, oid, lid, src_idx);
    Ok(count.to_string())
}

fn eval_empty(rt: &mut Runtime<'_>, args: &[Arg], check_empty: bool) -> MacroResult<String> {
    let count = match resolve_aspect_and_obj(rt, args, false)? {
        Some((oid, lid, src_idx)) => count_aspect_entries(rt.net, oid, lid, src_idx),
        None => 0,
    };
    let flag = if check_empty { count == 0 } else { count > 0 };
    Ok(bool_str(flag))
}

fn count_aspect_entries(net: &Network, oid: ObjectId, link_id: ObjectId, asp_idx: usize) -> usize {
    let Some(ldef) = net.link_def(link_id) else {
        return 0;
    };
    if ldef.ltype == LinkType::Virt {
        let aname = &ldef.aspects[asp_idx].name;
        net.nav_aspect_virtual_rows(oid, &ldef.name, aname)
            .map(|rows| rows.len())
            .unwrap_or(0)
    } else {
        net.facts_for_slot_arg(link_id, asp_idx, oid).len()
    }
}

enum AtResult {
    Empty,
    Obj(ObjectId),
    Scalar(String),
}

fn eval_at(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    Ok(match eval_at_typed(rt, args)? {
        AtResult::Empty => String::new(),
        AtResult::Obj(oid) => oid.get().to_string(),
        AtResult::Scalar(s) => s,
    })
}

fn eval_at_typed(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<AtResult> {
    let to_str = match find_named_arg(args, "TO") {
        Some(e) => Some(rt.eval_expr(e)?),
        None => None,
    };
    let near_str = match find_named_arg(args, "NEAR") {
        Some(e) => Some(rt.eval_expr(e)?),
        None => None,
    };

    let explicit_a = find_named_arg(args, "A")
        .map(|e| rt.eval_expr(e))
        .transpose()?;
    let pos = positional_exprs(args);
    let explicit_an = find_named_arg(args, "AN")
        .or_else(|| pos.first().copied())
        .map(|e| rt.eval_expr(e))
        .transpose()?;
    let explicit_o = find_named_arg(args, "O")
        .or_else(|| pos.get(1).copied())
        .map(|e| rt.eval_expr(e))
        .transpose()?;

    // Fast path: inside `FORASP`/`FORLINE`/`FOREACH` cursor without explicit override of object/aspect.
    if explicit_a.is_none() && explicit_an.is_none() && explicit_o.is_none() {
        if let Some(fc) = rt.fact_cursor.clone() {
            return eval_at_on_cursor(rt.net, &fc, to_str.as_deref(), near_str.as_deref());
        }
    }

    let explicit_oid = explicit_o.as_deref().and_then(parse_obj_id);
    let hint_obj = explicit_oid.or(rt.current_obj);
    let resolved_asp = resolve_aspect_spec(
        rt.net,
        hint_obj,
        explicit_a.as_deref(),
        explicit_an.as_deref(),
        rt.current_aspect,
    )
    .or_else(|| {
        if explicit_oid.is_none() {
            rt.fact_cursor.as_ref().and_then(|fc| {
                resolve_aspect_spec(
                    rt.net,
                    Some(fc.src_obj),
                    explicit_a.as_deref(),
                    explicit_an.as_deref(),
                    rt.current_aspect,
                )
            })
        } else {
            None
        }
    });
    let Some((lid, src_idx, _)) = resolved_asp else {
        return Ok(AtResult::Empty);
    };

    // Inside `FOREACH`/`FORASP`, when no explicit `O=` was provided and the requested aspect matches
    // the active cursor `(lid, src_idx)`, reuse the live cursor directly instead of substituting
    // `rt.current_obj` (the target object) as `src_obj`!
    if explicit_oid.is_none() {
        if let Some(fc) = rt.fact_cursor.clone() {
            if fc.link_id == lid && fc.src_aspect_idx == src_idx {
                return eval_at_on_cursor(rt.net, &fc, to_str.as_deref(), near_str.as_deref());
            }
        }
    }

    let Some(oid) = explicit_oid.or_else(|| effective_nav_object(rt, lid, src_idx)) else {
        return Ok(AtResult::Empty);
    };

    // If matching the active fact cursor on an explicit object too, respect current cursor position.
    if let Some(fc) = rt.fact_cursor.clone() {
        if fc.link_id == lid && fc.src_aspect_idx == src_idx && fc.src_obj == oid {
            return eval_at_on_cursor(rt.net, &fc, to_str.as_deref(), near_str.as_deref());
        }
    }

    // Build ad-hoc cursor positioned at index 0.
    let Some(ldef) = rt.net.link_def(lid) else {
        return Ok(AtResult::Empty);
    };
    let fc = if ldef.ltype == LinkType::Virt {
        let rows = rt
            .net
            .nav_aspect_virtual_rows(oid, &ldef.name, &ldef.aspects[src_idx].name)
            .unwrap_or_default();
        FactCursor {
            link_id: lid,
            src_aspect_idx: src_idx,
            src_obj: oid,
            pos_0based: 0,
            facts: Vec::new(),
            virt_rows: rows,
        }
    } else {
        let facts = rt.net.facts_for_slot_arg(lid, src_idx, oid);
        FactCursor {
            link_id: lid,
            src_aspect_idx: src_idx,
            src_obj: oid,
            pos_0based: 0,
            facts,
            virt_rows: Vec::new(),
        }
    };
    eval_at_on_cursor(rt.net, &fc, to_str.as_deref(), near_str.as_deref())
}

fn eval_at_on_cursor(
    net: &Network,
    fc: &FactCursor,
    to_str: Option<&str>,
    near_str: Option<&str>,
) -> MacroResult<AtResult> {
    let total = fc.total();
    if let Some(near) = near_str {
        match near.trim().to_ascii_uppercase().as_str() {
            "TOTAL" => return Ok(AtResult::Scalar(total.to_string())),
            "POS" => {
                return Ok(AtResult::Scalar(if total > 0 {
                    (fc.pos_0based + 1).to_string()
                } else {
                    "0".to_string()
                }))
            }
            "ISFIRST" => return Ok(AtResult::Scalar(bool_str(total > 0 && fc.pos_0based == 0))),
            "ISLAST" => {
                return Ok(AtResult::Scalar(bool_str(
                    total > 0 && fc.pos_0based + 1 == total,
                )))
            }
            _ => {}
        }
    }
    if total == 0 {
        return Ok(AtResult::Empty);
    }
    let idx = match near_str.map(|s| s.trim().to_ascii_uppercase()) {
        None => fc.pos_0based,
        Some(ref s) if s == "FIRST" => 0,
        Some(ref s) if s == "LAST" => total - 1,
        Some(ref s) if s == "PREV" => {
            if fc.pos_0based == 0 {
                return Ok(AtResult::Empty);
            }
            fc.pos_0based - 1
        }
        Some(ref s) if s == "NEXT" => {
            if fc.pos_0based + 1 >= total {
                return Ok(AtResult::Empty);
            }
            fc.pos_0based + 1
        }
        Some(ref s) => {
            let offset = s.parse::<isize>().unwrap_or(0);
            let target = fc.pos_0based as isize + offset;
            if target < 0 || (target as usize) >= total {
                return Ok(AtResult::Empty);
            }
            target as usize
        }
    };

    let Some(ldef) = net.link_def(fc.link_id) else {
        return Ok(AtResult::Empty);
    };
    let Some(dst_idx) = resolve_target_aspect_idx(ldef, fc.src_aspect_idx, to_str) else {
        return Ok(AtResult::Empty);
    };

    if !fc.virt_rows.is_empty() {
        if let Some(arg) = fc.virt_rows.get(idx).and_then(|r| r.args.get(dst_idx)) {
            if let Some(oid) = arg.object_id {
                return Ok(AtResult::Obj(oid));
            }
            if !arg.display.is_empty() {
                return Ok(AtResult::Scalar(arg.display.clone()));
            }
        }
        return Ok(AtResult::Empty);
    }
    let oid = fc
        .facts
        .get(idx)
        .and_then(|&fid| net.fact(fid))
        .and_then(|f| f.args.get(dst_idx).copied());
    Ok(match oid {
        Some(id) => AtResult::Obj(id),
        None => AtResult::Empty,
    })
}

// -----------------------------------------------------------------------------
// Context & Loop Operators (`ON`, `FOROBJ`, `FORDB`, `FORCLASSES`, `FORALLASP`, `FOREACH`, `FORASP`)
// -----------------------------------------------------------------------------

fn eval_on(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    eval_forobj(rt, args, None)
}

pub(crate) fn eval_forobj(
    rt: &mut Runtime<'_>,
    args: &[Arg],
    compound_body: Option<&Template>,
) -> MacroResult<String> {
    let pos = positional_exprs(args);
    let ret_expr = find_named_arg(args, "RET").or_else(|| {
        if find_named_arg(args, "O").is_some()
            || (find_named_arg(args, "N").is_some() && find_named_arg(args, "C").is_some())
        {
            pos.last().copied()
        } else if pos.len() >= 2 {
            pos.last().copied()
        } else {
            None
        }
    });

    let explicit_oid = if let Some(oe) = find_named_arg(args, "O") {
        parse_obj_id(&rt.eval_expr(oe)?)
    } else if let (Some(ne), Some(ce)) = (find_named_arg(args, "N"), find_named_arg(args, "C")) {
        let n = rt.eval_expr(ne)?;
        let c = rt.eval_expr(ce)?;
        find_object_by_name_class(rt.net, &n, &c)
    } else if let Some(first) = pos.first() {
        if ret_expr.is_some_and(|r| std::ptr::eq(r, *first)) {
            rt.current_obj
        } else {
            parse_obj_id(&rt.eval_expr(first)?)
        }
    } else {
        rt.current_obj
    };

    let explicit_a = find_named_arg(args, "A")
        .map(|e| rt.eval_expr(e))
        .transpose()?;
    let explicit_an = find_named_arg(args, "AN")
        .map(|e| rt.eval_expr(e))
        .transpose()?;
    let new_aspect = if explicit_a.is_some() || explicit_an.is_some() {
        resolve_aspect_spec(
            rt.net,
            explicit_oid,
            explicit_a.as_deref(),
            explicit_an.as_deref(),
            rt.current_aspect,
        )
        .map(|(_, _, sid)| sid)
    } else {
        rt.current_aspect
    };

    let saved_obj = rt.current_obj;
    let saved_asp = rt.current_aspect;
    let saved_owner = rt.aspect_owner_obj;
    let saved_fc = rt.fact_cursor.clone();

    rt.current_obj = explicit_oid.filter(|id| rt.net.object(*id).is_some());
    rt.current_aspect = new_aspect;
    rt.aspect_owner_obj = None;
    rt.fact_cursor = None;

    let res = (|| -> MacroResult<String> {
        let mut out = String::new();
        if let Some(re) = ret_expr {
            out.push_str(&rt.eval_expr(re)?);
        }
        if let Some(tpl) = compound_body {
            out.push_str(&rt.eval_template(tpl)?);
        }
        Ok(out)
    })();

    rt.current_obj = saved_obj;
    rt.current_aspect = saved_asp;
    rt.aspect_owner_obj = saved_owner;
    rt.fact_cursor = saved_fc;
    res
}

pub(crate) fn eval_fordb(
    rt: &mut Runtime<'_>,
    args: &[Arg],
    compound_body: Option<&Template>,
) -> MacroResult<String> {
    // Single-workspace mode: execute body directly against the active workspace.
    let pos = positional_exprs(args);
    let ret_expr = find_named_arg(args, "RET").or_else(|| {
        if find_named_arg(args, "D").is_some() {
            pos.first().copied()
        } else {
            pos.get(1).copied()
        }
    });
    let mut out = String::new();
    if let Some(re) = ret_expr {
        out.push_str(&rt.eval_expr(re)?);
    }
    if let Some(tpl) = compound_body {
        out.push_str(&rt.eval_template(tpl)?);
    }
    Ok(out)
}

pub(crate) fn eval_forclasses(
    rt: &mut Runtime<'_>,
    args: &[Arg],
    compound_body: Option<&Template>,
) -> MacroResult<String> {
    let pos = positional_exprs(args);
    let ret_expr = find_named_arg(args, "RET").or_else(|| pos.last().copied());
    let include_nucleo = find_named_arg(args, "NUCLEO")
        .map(|e| rt.eval_expr(e))
        .transpose()?
        .is_some_and(|s| is_truthy(&s));
    let class_ids: Vec<ObjectId> = rt
        .net
        .nav_classes(include_nucleo)
        .into_iter()
        .map(|c| c.id)
        .collect();

    if let Some(tpl) = compound_body {
        if tpl.has_portion() {
            let items = class_ids
                .into_iter()
                .map(|cid| LoopStepItem::Object {
                    obj: Some(cid),
                    aspect: None,
                    fact_cursor: None,
                })
                .collect();
            return rt.run_portion_loop(items, ret_expr.cloned(), tpl);
        }
    }

    let total = class_ids.len();
    let mut out = String::new();
    for (i, cid) in class_ids.into_iter().enumerate() {
        rt.tick()?;
        let step_out = rt.run_with_loop_item(
            LoopStepItem::Object {
                obj: Some(cid),
                aspect: None,
                fact_cursor: None,
            },
            i + 1 == total,
            |rt| {
                let mut part = String::new();
                if let Some(re) = ret_expr {
                    part.push_str(&rt.eval_expr(re)?);
                }
                if let Some(tpl) = compound_body {
                    if !rt.is_break_active() {
                        part.push_str(&rt.eval_template(tpl)?);
                    }
                }
                Ok(part)
            },
        )?;
        rt.check_output_len(out.len() + step_out.len())?;
        out.push_str(&step_out);
    }
    Ok(out)
}

pub(crate) fn eval_for_aspects(
    rt: &mut Runtime<'_>,
    args: &[Arg],
    compound_body: Option<&Template>,
    non_empty_only: bool,
) -> MacroResult<String> {
    let pos = positional_exprs(args);
    let has_named_obj = find_named_arg(args, "O").is_some() || find_named_arg(args, "N").is_some();
    let ret_expr = find_named_arg(args, "RET").or_else(|| {
        if has_named_obj {
            pos.last().copied()
        } else if pos.len() == 1 || pos.len() >= 3 {
            pos.last().copied()
        } else {
            None
        }
    });

    let oid = if has_named_obj {
        resolve_obj_arg(rt, args, usize::MAX)?
    } else if pos.len() >= 2 {
        let n = rt.eval_expr(pos[0])?;
        let c = rt.eval_expr(pos[1])?;
        find_object_by_name_class(rt.net, &n, &c)
    } else {
        rt.current_obj
    };
    let Some(oid) = oid else {
        return Ok(String::new());
    };

    let include_nucleo = find_named_arg(args, "NUCLEO")
        .map(|e| rt.eval_expr(e))
        .transpose()?
        .is_some_and(|s| is_truthy(&s));
    let summaries = if non_empty_only {
        rt.net
            .nav_non_empty_aspects(oid, include_nucleo)
            .unwrap_or_default()
    } else {
        rt.net
            .nav_all_aspects(oid, include_nucleo)
            .unwrap_or_default()
    };
    let slots: Vec<ObjectId> = summaries
        .into_iter()
        .filter_map(|s| {
            rt.net
                .link_def(s.link_id)?
                .aspects
                .get(s.aspect_idx)
                .map(|a| a.id)
        })
        .collect();

    if let Some(tpl) = compound_body {
        if tpl.has_portion() {
            let items = slots
                .into_iter()
                .map(|slot_id| LoopStepItem::Aspect { obj: oid, slot_id })
                .collect();
            return rt.run_portion_loop(items, ret_expr.cloned(), tpl);
        }
    }

    let total = slots.len();
    let mut out = String::new();
    for (i, slot_id) in slots.into_iter().enumerate() {
        rt.tick()?;
        let step_out = rt.run_with_loop_item(
            LoopStepItem::Aspect { obj: oid, slot_id },
            i + 1 == total,
            |rt| {
                let mut part = String::new();
                if let Some(re) = ret_expr {
                    part.push_str(&rt.eval_expr(re)?);
                }
                if let Some(tpl) = compound_body {
                    if !rt.is_break_active() {
                        part.push_str(&rt.eval_template(tpl)?);
                    }
                }
                Ok(part)
            },
        )?;
        rt.check_output_len(out.len() + step_out.len())?;
        out.push_str(&step_out);
    }
    Ok(out)
}

pub(crate) fn eval_foreach(
    rt: &mut Runtime<'_>,
    args: &[Arg],
    compound_body: Option<&Template>,
) -> MacroResult<String> {
    eval_aspect_link_loop(rt, args, compound_body, true)
}

pub(crate) fn eval_forasp(
    rt: &mut Runtime<'_>,
    args: &[Arg],
    compound_body: Option<&Template>,
) -> MacroResult<String> {
    eval_aspect_link_loop(rt, args, compound_body, false)
}

/// Unified implementation for `FOREACH`/`FORALLOBJ` (`switch_to_target = true`) and
/// `FORASP`/`FORLINE` (`switch_to_target = false`) supporting `REAL` and `VIRT` links,
/// `TO=`, `POS`, `NUM`, `BY`, `INIT`, `FROM`, `FROMOBJ`, `IF`, `ITER`, `WHILE`, `UNTIL`,
/// `RET`, `<#PORTION>`, and `<#BREAK>` (`abrisref.htm` 2.41, 2.42, 2.45, 2.46).
fn eval_aspect_link_loop(
    rt: &mut Runtime<'_>,
    args: &[Arg],
    compound_body: Option<&Template>,
    switch_to_target: bool,
) -> MacroResult<String> {
    let mut a_str: Option<String> = None;
    let mut an_str: Option<String> = None;
    let mut o_str: Option<String> = None;
    let mut n_str: Option<String> = None;
    let mut c_str: Option<String> = None;
    let mut to_str: Option<String> = None;
    let mut pos_start: usize = 1;
    let mut num_limit: Option<usize> = None;
    let mut by_step: usize = 1;
    let mut from_obj_id: Option<ObjectId> = None;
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
                "A" => a_str = Some(rt.eval_expr(value)?),
                "AN" => an_str = Some(rt.eval_expr(value)?),
                "O" => o_str = Some(rt.eval_expr(value)?),
                "N" => n_str = Some(rt.eval_expr(value)?),
                "C" => c_str = Some(rt.eval_expr(value)?),
                "TO" => to_str = Some(rt.eval_expr(value)?),
                "POS" => pos_start = (parse_num(&rt.eval_expr(value)?) as isize).max(1) as usize,
                "NUM" => num_limit = Some(parse_num(&rt.eval_expr(value)?).max(0.0) as usize),
                "BY" => by_step = (parse_num(&rt.eval_expr(value)?) as isize).max(1) as usize,
                "FROMOBJ" => from_obj_id = parse_obj_id(&rt.eval_expr(value)?),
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

    // Determine positional aspect name & optional trailing body expression.
    if a_str.is_none() && an_str.is_none() {
        if compound_body.is_some() {
            if let Some(first) = positional.first() {
                an_str = Some(rt.eval_expr(first)?);
            }
            if ret_expr.is_none() && positional.len() >= 2 {
                ret_expr = positional.last().copied();
            }
        } else if positional.len() >= 2 {
            an_str = Some(rt.eval_expr(positional[0])?);
            if ret_expr.is_none() {
                ret_expr = positional.last().copied();
            }
        } else if positional.len() == 1 && ret_expr.is_none() {
            ret_expr = Some(positional[0]);
        }
    } else if ret_expr.is_none() && !positional.is_empty() {
        ret_expr = positional.last().copied();
    }

    let explicit_oid = if let Some(ref o) = o_str {
        parse_obj_id(o)
    } else if let (Some(ref n), Some(ref c)) = (&n_str, &c_str) {
        find_object_by_name_class(rt.net, n, c)
    } else {
        None
    };

    let hint_obj = explicit_oid.or(rt.current_obj);
    let Some((lid, src_idx, src_slot_id)) = resolve_aspect_spec(
        rt.net,
        hint_obj,
        a_str.as_deref(),
        an_str.as_deref(),
        rt.current_aspect,
    ) else {
        return Ok(String::new());
    };
    let Some(oid) = explicit_oid.or_else(|| effective_nav_object(rt, lid, src_idx)) else {
        return Ok(String::new());
    };
    let Some(ldef) = rt.net.link_def(lid).cloned() else {
        return Ok(String::new());
    };
    let dst_idx = resolve_target_aspect_idx(&ldef, src_idx, to_str.as_deref());

    let mut out = String::new();
    if let Some(ie) = init_expr {
        let s = rt.eval_expr(ie)?;
        rt.check_output_len(out.len() + s.len())?;
        out.push_str(&s);
    }

    // Collect either virtual tuples or materialized facts.
    let (facts, virt_rows) = if ldef.ltype == LinkType::Virt {
        let rows = rt
            .net
            .nav_aspect_virtual_rows(oid, &ldef.name, &ldef.aspects[src_idx].name)
            .unwrap_or_default();
        (Vec::new(), rows)
    } else {
        (rt.net.facts_for_slot_arg(lid, src_idx, oid), Vec::new())
    };
    let total_raw = if !virt_rows.is_empty() {
        virt_rows.len()
    } else {
        facts.len()
    };

    // Build step items respecting POS, BY, NUM, and FROMOBJ.
    let mut items: Vec<LoopStepItem> = Vec::new();
    let mut from_obj_seen = from_obj_id.is_none();
    let mut idx = pos_start.saturating_sub(1);
    while idx < total_raw {
        let target_oid = if !virt_rows.is_empty() {
            dst_idx.and_then(|di| virt_rows[idx].args.get(di)?.object_id)
        } else {
            dst_idx.and_then(|di| rt.net.fact(facts[idx])?.args.get(di).copied())
        };

        if !from_obj_seen {
            if target_oid == from_obj_id {
                from_obj_seen = true;
            } else {
                idx += by_step;
                continue;
            }
        }
        if let Some(max_n) = num_limit {
            if items.len() >= max_n {
                break;
            }
        }

        let fc = FactCursor {
            link_id: lid,
            src_aspect_idx: src_idx,
            src_obj: oid,
            pos_0based: idx,
            facts: facts.clone(),
            virt_rows: virt_rows.clone(),
        };
        let step_obj = if switch_to_target {
            target_oid
        } else {
            Some(oid)
        };
        items.push(LoopStepItem::Object {
            obj: step_obj,
            aspect: Some(src_slot_id),
            fact_cursor: Some(fc),
        });
        idx += by_step;
    }

    if let Some(tpl) = compound_body {
        if tpl.has_portion() {
            let filtered =
                filter_portion_items(rt, items, from_expr, if_expr, while_expr, until_expr)?;
            let part = rt.run_portion_loop(filtered, ret_expr.cloned(), tpl)?;
            rt.check_output_len(out.len() + part.len())?;
            out.push_str(&part);
            return Ok(out);
        }
    }

    let total = items.len();
    let mut from_active = from_expr.is_none();
    for (step_i, item) in items.into_iter().enumerate() {
        rt.tick()?;
        let is_last = step_i + 1 == total;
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

// -----------------------------------------------------------------------------
// DDL Export & HTML Presentation (`CODE`, `ASP`, `ASPECT`, `OBJFORM`, `REFER`, `URL`, `HREF`)
// -----------------------------------------------------------------------------

fn eval_code(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let kind = find_named_arg(args, "TYPE")
        .map(|e| rt.eval_expr(e))
        .transpose()?
        .unwrap_or_else(|| "ALL".to_string());
    let scope = ExportScope::from_str_name(&kind).unwrap_or(ExportScope::All);
    Ok(export_ddl_scoped(rt.net, scope))
}

fn eval_asp(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    match eval_at_typed(rt, args)? {
        AtResult::Empty => Ok(String::new()),
        AtResult::Scalar(s) => Ok(html_escape(&s)),
        AtResult::Obj(oid) => {
            let Some(rec) = rt.net.object(oid) else {
                return Ok(String::new());
            };
            if let Some(ref val) = rec.value {
                return Ok(val.to_abrial_string());
            }
            let label = format_object_display(rt.net, oid);
            Ok(format!(
                "<a href='ab://ab/O={}'>{}</a>",
                oid.get(),
                html_escape(&label)
            ))
        }
    }
}

fn eval_aspect_render(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let Some((oid, lid, src_idx)) = resolve_aspect_and_obj(rt, args, true)? else {
        return Ok(String::new());
    };
    let Some(ldef) = rt.net.link_def(lid) else {
        return Ok(String::new());
    };
    let Some(dst_idx) = default_target_aspect_idx(ldef, src_idx) else {
        // Unary aspect: render aspect name if present.
        let present = count_aspect_entries(rt.net, oid, lid, src_idx) > 0;
        return Ok(if present {
            ldef.aspects[src_idx].name.clone()
        } else {
            String::new()
        });
    };
    let rendered: Vec<String> = if ldef.ltype == LinkType::Virt {
        rt.net
            .nav_aspect_virtual_rows(oid, &ldef.name, &ldef.aspects[src_idx].name)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|r| {
                let arg = r.args.get(dst_idx)?;
                if let Some(tid) = arg.object_id {
                    let label = format_object_display(rt.net, tid);
                    if rt.net.object(tid).is_some_and(|o| o.value.is_some()) {
                        Some(html_escape(&label))
                    } else {
                        Some(format!(
                            "<a href='ab://ab/O={}'>{}</a>",
                            tid.get(),
                            html_escape(&label)
                        ))
                    }
                } else if !arg.display.is_empty() {
                    Some(html_escape(&arg.display))
                } else {
                    None
                }
            })
            .collect()
    } else {
        rt.net
            .facts_for_slot_arg(lid, src_idx, oid)
            .into_iter()
            .filter_map(|fid| {
                let tid = rt.net.fact(fid)?.args.get(dst_idx).copied()?;
                let label = format_object_display(rt.net, tid);
                if rt.net.object(tid).is_some_and(|o| o.value.is_some()) {
                    Some(html_escape(&label))
                } else {
                    Some(format!(
                        "<a href='ab://ab/O={}'>{}</a>",
                        tid.get(),
                        html_escape(&label)
                    ))
                }
            })
            .collect()
    };
    Ok(rendered.join(" "))
}

fn eval_objform(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let Some(oid) = resolve_obj_arg(rt, args, 0)? else {
        return Ok(String::new());
    };
    let Some(rec) = rt.net.object(oid) else {
        return Ok(String::new());
    };
    let cls_name = rt
        .net
        .class_def(rec.class_id)
        .map(|c| c.name.as_str())
        .unwrap_or("TOBJ");
    let label = format_object_display(rt.net, oid);
    let mut html = format!(
        "<table border=\"1\"><tr><th>{} [#{}]</th><th>{}</th></tr>",
        html_escape(cls_name),
        oid.get(),
        html_escape(&label)
    );
    for asp in rt.net.nav_non_empty_aspects(oid, false).unwrap_or_default() {
        let Some(ldef) = rt.net.link_def(asp.link_id) else {
            continue;
        };
        let vals: Vec<String> = if ldef.arity() == 1 {
            vec!["true".to_string()]
        } else if let Some(dst_idx) = default_target_aspect_idx(ldef, asp.aspect_idx) {
            if asp.is_virtual {
                rt.net
                    .nav_aspect_virtual_rows(oid, &asp.link_name, &asp.aspect_name)
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|r| r.args.get(dst_idx).map(|a| html_escape(&a.display)))
                    .collect()
            } else {
                rt.net
                    .facts_for_slot_arg(asp.link_id, asp.aspect_idx, oid)
                    .into_iter()
                    .filter_map(|fid| {
                        let tid = rt.net.fact(fid)?.args.get(dst_idx).copied()?;
                        Some(html_escape(&format_object_display(rt.net, tid)))
                    })
                    .collect()
            }
        } else {
            Vec::new()
        };
        html.push_str(&format!(
            "<tr><td><b>{}\\{}</b></td><td>{}</td></tr>",
            html_escape(&asp.link_name),
            html_escape(&asp.aspect_name),
            vals.join(", ")
        ));
    }
    html.push_str("</table>");
    Ok(html)
}

fn eval_url(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let mut params: Vec<(String, String)> = Vec::new();
    let pos = positional_exprs(args);
    let mut has_m = false;
    let mut has_act = false;
    let mut has_obj = false;
    for arg in args {
        if let Arg::Named { name, value } = arg {
            if name == "ATAG" || name == "RET" {
                continue;
            }
            let v = rt.eval_expr(value)?;
            if name == "M" {
                has_m = true;
            }
            if name == "ACT" {
                has_act = true;
            }
            if name == "O" || name == "N" {
                has_obj = true;
            }
            params.push((name.clone(), v));
        }
    }
    if !has_m && !has_act {
        if let Some(first) = pos.first() {
            let m = rt.eval_expr(first)?;
            if !m.is_empty() {
                params.insert(0, ("M".to_string(), m));
            }
        }
    }
    if !has_obj {
        if let Some(oid) = rt.current_obj {
            params.insert(0, ("O".to_string(), oid.get().to_string()));
        }
    }
    let query = params
        .into_iter()
        .map(|(k, v)| format!("{k}={}", url_encode_line(&v)))
        .collect::<Vec<_>>()
        .join("&");
    Ok(format!("ab://ab/{query}"))
}

fn eval_refer(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let href = eval_url(rt, args)?;
    let atag = find_named_arg(args, "ATAG")
        .map(|e| rt.eval_expr(e))
        .transpose()?
        .unwrap_or_default();
    let pos = positional_exprs(args);
    let text = if let Some(re) = find_named_arg(args, "RET") {
        rt.eval_expr(re)?
    } else if pos.len() >= 2 {
        rt.eval_expr(pos.last().unwrap())?
    } else if let Some(oid) = resolve_obj_arg(rt, args, usize::MAX)? {
        format_object_display(rt.net, oid)
    } else {
        href.clone()
    };
    let extra = if atag.is_empty() {
        String::new()
    } else {
        format!(" {atag}")
    };
    Ok(format!("<a href='{href}'{extra}>{text}</a>"))
}

pub(crate) fn eval_href_compound(
    rt: &mut Runtime<'_>,
    args: &[Arg],
    body: &Template,
) -> MacroResult<String> {
    let href = eval_url(rt, args)?;
    let inner = rt.eval_template(body)?;
    Ok(format!("<a href='{href}'>{inner}</a>"))
}

fn eval_rootref(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    let mut env = rt.env.clone();
    let pos = positional_exprs(args);
    if let Some(p_expr) = find_named_arg(args, "POS") {
        env.insert("POS".to_string(), rt.eval_expr(p_expr)?);
    } else if let Some(delta_expr) = pos.first() {
        let cur_pos = env.get("POS").map(|s| parse_num(s)).unwrap_or(1.0);
        let delta = parse_num(&rt.eval_expr(delta_expr)?);
        env.insert(
            "POS".to_string(),
            format!("{}", (cur_pos + delta).max(1.0) as i64),
        );
    }
    if let Some(n_expr) = find_named_arg(args, "NUM").or_else(|| pos.get(1).copied()) {
        env.insert("NUM".to_string(), rt.eval_expr(n_expr)?);
    }
    let mut parts = vec![format!("M={}", url_encode_line(&rt.macname))];
    if let Some(oid) = rt.current_obj {
        parts.push(format!("O={}", oid.get()));
    }
    for (k, v) in env {
        parts.push(format!("{k}={}", url_encode_line(&v)));
    }
    Ok(format!("ab://ab/{}", parts.join("&")))
}

// -----------------------------------------------------------------------------
// Database Mutation Primitives (gated by `allow_mutations`)
// -----------------------------------------------------------------------------

fn eval_mut_nitm(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    rt.require_mutations("_NITM")?;
    let c_name = match find_named_arg(args, "C") {
        Some(e) => rt.eval_expr(e)?,
        None => return Ok(String::new()),
    };
    let Some(cid) = rt.net.class_id(c_name.trim()) else {
        return Ok(String::new());
    };
    let n_opt = find_named_arg(args, "N")
        .map(|e| rt.eval_expr(e))
        .transpose()?;
    let oid = if let Some(n) = n_opt.filter(|s| !s.trim().is_empty()) {
        if let Some(parent_o) = find_named_arg(args, "O")
            .map(|e| rt.eval_expr(e))
            .transpose()?
            .and_then(|s| parse_obj_id(&s))
            .filter(|&p| p != cid)
        {
            rt.net.get_or_create_local_item(parent_o, cid, n.trim())?
        } else {
            rt.net.get_or_create_item(cid, n.trim())?
        }
    } else {
        rt.net.create_data_object(cid)?
    };
    rt.mutated = true;
    Ok(oid.get().to_string())
}

fn eval_mut_link(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    rt.require_mutations("_LINK")?;
    let Some(lid) = resolve_link_for_mutation(rt, args)? else {
        return Ok(String::new());
    };
    let Some(ldef) = rt.net.link_def(lid).cloned() else {
        return Ok(String::new());
    };
    let mut fact_args = Vec::with_capacity(ldef.arity());
    let mut created_vals = Vec::new();
    for i in 0..ldef.arity() {
        let o_key = format!("O{}", i + 1);
        let v_key = format!("V{}", i + 1);
        if let Some(oe) = find_named_arg(args, &o_key) {
            let s = rt.eval_expr(oe)?;
            let Some(oid) = parse_obj_id(&s) else {
                for vid in created_vals {
                    let _ = rt.net.delete_object(vid);
                }
                return Ok(String::new());
            };
            fact_args.push(oid);
        } else if let Some(ve) = find_named_arg(args, &v_key) {
            let s = rt.eval_expr(ve)?;
            let val = parse_value_for_domain(rt.net, ldef.aspects[i].form.domain_class, &s);
            let vid = rt.net.create_value_object(val);
            created_vals.push(vid);
            fact_args.push(vid);
        } else {
            for vid in created_vals {
                let _ = rt.net.delete_object(vid);
            }
            return Ok(String::new());
        }
    }
    let res = if ldef.ltype == LinkType::Event {
        rt.net.assert_event_tx(lid, fact_args)
    } else {
        rt.net.assert_fact_tx(lid, fact_args)
    };
    let report = match res {
        Ok(r) => r,
        Err(e) => {
            for vid in created_vals {
                let _ = rt.net.delete_object(vid);
            }
            return Err(e.into());
        }
    };
    rt.mutated = true;
    Ok(report
        .root_fact
        .map(|f| f.get().to_string())
        .unwrap_or_else(ok_true))
}

fn eval_mut_blnk(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    rt.require_mutations("_BLNK")?;
    let Some((oid, lid, src_idx)) = resolve_aspect_and_obj(rt, args, false)? else {
        return Ok(String::new());
    };
    let Some(ldef) = rt.net.link_def(lid).cloned() else {
        return Ok(String::new());
    };
    if ldef.arity() != 2 {
        return Ok(String::new());
    }
    let dst_idx = 1 - src_idx;
    let mut created_target: Option<ObjectId> = None;
    let target_oid = if let Some(te) = find_named_arg(args, "TO") {
        let s = rt.eval_expr(te)?;
        let Some(tid) = parse_obj_id(&s) else {
            return Ok(String::new());
        };
        tid
    } else {
        let dst_cls = ldef.aspects[dst_idx].form.domain_class;
        let categ = rt.net.class_def(dst_cls).map(|c| c.categ);
        let id = match categ {
            Some(Categ::Value) => rt
                .net
                .create_value_object(parse_value_for_domain(rt.net, dst_cls, "")),
            _ => rt.net.create_data_object(dst_cls)?,
        };
        created_target = Some(id);
        id
    };
    let fact_args = if src_idx == 0 {
        vec![oid, target_oid]
    } else {
        vec![target_oid, oid]
    };
    if let Err(e) = rt.net.assert_fact_tx(lid, fact_args) {
        if let Some(cid) = created_target {
            let _ = rt.net.delete_object(cid);
        }
        return Err(e.into());
    }
    rt.mutated = true;
    Ok(target_oid.get().to_string())
}

fn eval_mut_delk(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    rt.require_mutations("_DELK")?;
    if let Some(lk_expr) = find_named_arg(args, "LK") {
        let s = rt.eval_expr(lk_expr)?;
        let Some(raw) = s.trim().parse::<u64>().ok().and_then(FactId::new) else {
            return Ok(String::new());
        };
        let _ = rt.net.retract_fact_tx(raw)?;
        rt.mutated = true;
        return Ok(raw.get().to_string());
    }
    let Some(lid) = resolve_link_for_mutation(rt, args)? else {
        return Ok(String::new());
    };
    let Some(ldef) = rt.net.link_def(lid).cloned() else {
        return Ok(String::new());
    };
    let mut target_args: Vec<Option<ObjectId>> = Vec::with_capacity(ldef.arity());
    let mut target_vals: Vec<Option<String>> = Vec::with_capacity(ldef.arity());
    for i in 0..ldef.arity() {
        let o_key = format!("O{}", i + 1);
        let v_key = format!("V{}", i + 1);
        if let Some(oe) = find_named_arg(args, &o_key) {
            target_args.push(parse_obj_id(&rt.eval_expr(oe)?));
            target_vals.push(None);
        } else if let Some(ve) = find_named_arg(args, &v_key) {
            target_args.push(None);
            target_vals.push(Some(rt.eval_expr(ve)?));
        } else {
            return Ok(String::new());
        }
    }
    let matched = rt.net.facts_of_link(lid).into_iter().find(|&fid| {
        let Some(f) = rt.net.fact(fid) else {
            return false;
        };
        if f.args.len() != ldef.arity() {
            return false;
        }
        (0..ldef.arity()).all(|i| {
            if let Some(expected_oid) = target_args[i] {
                f.args[i] == expected_oid
            } else if let Some(ref expected_val) = target_vals[i] {
                rt.net
                    .object(f.args[i])
                    .and_then(|o| o.value.as_ref())
                    .is_some_and(|v| v.to_abrial_string() == *expected_val)
            } else {
                false
            }
        })
    });
    if let Some(fid) = matched {
        let _ = rt.net.retract_fact_tx(fid)?;
        rt.mutated = true;
        Ok(fid.get().to_string())
    } else {
        Ok(String::new())
    }
}

fn eval_mut_dela(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    rt.require_mutations("_DELA")?;
    let Some((oid, lid, src_idx)) = resolve_aspect_and_obj(rt, args, false)? else {
        return Ok(String::new());
    };
    let deleted = rt.net.delete_aspect_links(oid, lid, src_idx)?;
    if deleted > 0 {
        rt.mutated = true;
    }
    Ok(ok_true())
}

fn eval_mut_deli(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    rt.require_mutations("_DELI")?;
    let Some(oid) = resolve_obj_arg(rt, args, 0)? else {
        return Ok(String::new());
    };
    rt.net.delete_object(oid)?;
    rt.mutated = true;
    Ok(ok_true())
}

fn eval_mut_edit(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    rt.require_mutations("_EDIT")?;
    let Some(val_expr) = find_named_arg(args, "_VAL") else {
        return Ok(String::new());
    };
    let new_str = rt.eval_expr(val_expr)?;
    let Some((oid, lid, src_idx)) = resolve_aspect_and_obj(rt, args, false)? else {
        return Ok(String::new());
    };
    let Some(ldef) = rt.net.link_def(lid).cloned() else {
        return Ok(String::new());
    };
    if ldef.arity() != 2 {
        return Ok(String::new());
    }
    let dst_idx = 1 - src_idx;
    let dst_cls = ldef.aspects[dst_idx].form.domain_class;
    let new_val = parse_value_for_domain(rt.net, dst_cls, &new_str);
    let existing = rt.net.facts_for_slot_arg(lid, src_idx, oid);
    if let Some(&fid) = existing.first() {
        if let Some(val_oid) = rt.net.fact(fid).and_then(|f| f.args.get(dst_idx).copied()) {
            let _ = rt.net.update_value_tx(val_oid, new_val)?;
            rt.mutated = true;
            return Ok(ok_true());
        }
    }
    let val_oid = rt.net.create_value_object(new_val);
    let fact_args = if src_idx == 0 {
        vec![oid, val_oid]
    } else {
        vec![val_oid, oid]
    };
    if let Err(e) = rt.net.assert_fact_tx(lid, fact_args) {
        let _ = rt.net.delete_object(val_oid);
        return Err(e.into());
    }
    rt.mutated = true;
    Ok(ok_true())
}

fn eval_mut_text(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    rt.require_mutations("_TEXT")?;
    let Some(val_expr) = find_named_arg(args, "_VAL") else {
        return Ok(String::new());
    };
    let new_str = rt.eval_expr(val_expr)?;
    let Some(oid) = resolve_obj_arg(rt, args, 0)? else {
        return Ok(String::new());
    };
    let Some(rec) = rt.net.object(oid).cloned() else {
        return Ok(String::new());
    };
    if rec.value.is_some() {
        let new_val = parse_value_for_domain(rt.net, rec.class_id, &new_str);
        let _ = rt.net.update_value_tx(oid, new_val)?;
    } else {
        rt.net.rename_object(oid, &new_str)?;
    }
    rt.mutated = true;
    Ok(ok_true())
}

fn eval_mut_swap(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    rt.require_mutations("_SWAP")?;
    let Some((oid, lid, _)) = resolve_aspect_and_obj(rt, args, false)? else {
        return Ok(String::new());
    };
    let _ = rt.net.toggle_unary_fact(lid, oid)?;
    rt.mutated = true;
    Ok(ok_true())
}

fn eval_mut_rename(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    rt.require_mutations("RENAME")?;
    let Some(to_expr) = find_named_arg(args, "TO") else {
        return Ok(String::new());
    };
    let new_name = rt.eval_expr(to_expr)?;
    let Some(oid) = resolve_obj_arg(rt, args, 0)? else {
        return Ok(String::new());
    };
    rt.net.rename_object(oid, new_name.trim())?;
    rt.mutated = true;
    Ok(ok_true())
}

fn eval_mut_move(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    rt.require_mutations("MOVE")?;
    let Some((oid, lid, src_idx)) = resolve_aspect_and_obj(rt, args, false)? else {
        return Ok(String::new());
    };
    let Some(ldef) = rt.net.link_def(lid).cloned() else {
        return Ok(String::new());
    };
    let list_idx = (0..ldef.arity())
        .find(|&i| i != src_idx && ldef.aspects[i].form.aspect_type == AspectType::List);
    let Some(list_idx) = list_idx else {
        return Ok(String::new());
    };
    let fids = rt.net.facts_for_slot_arg(lid, src_idx, oid);
    let Some(&fid) = fids.first() else {
        return Ok(String::new());
    };
    let Some(list_owner) = rt.net.fact(fid).and_then(|f| f.args.get(list_idx).copied()) else {
        return Ok(String::new());
    };
    let bucket = rt.net.facts_for_slot_arg(lid, list_idx, list_owner);
    let Some(cur_pos) = bucket.iter().position(|&x| x == fid) else {
        return Ok(String::new());
    };
    let new_pos = if let Some(pe) = find_named_arg(args, "POS") {
        let p = parse_num(&rt.eval_expr(pe)?) as isize;
        if p <= 0 || (p as usize) > bucket.len() {
            bucket.len().saturating_sub(1)
        } else {
            (p - 1) as usize
        }
    } else if let Some(se) = find_named_arg(args, "STEP") {
        let step = parse_num(&rt.eval_expr(se)?) as isize;
        let target = cur_pos as isize + step;
        target.clamp(0, bucket.len().saturating_sub(1) as isize) as usize
    } else {
        return Ok(String::new());
    };
    rt.net
        .move_list_fact(lid, list_idx, list_owner, fid, new_pos)?;
    rt.mutated = true;
    Ok(ok_true())
}

fn eval_mut_load(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<String> {
    rt.require_mutations("_LOAD")?;
    let Some(te) = find_named_arg(args, "TEXT") else {
        rt.warnings
            .push("_LOAD FILE=... is disabled in sandbox; pass TEXT=...".to_string());
        return Ok(String::new());
    };
    let ddl = rt.eval_expr(te)?;
    let _ = load_ddl(rt.net, &ddl, true)?;
    rt.mutated = true;
    Ok(ok_true())
}

// -----------------------------------------------------------------------------
// Argument Extraction Utilities
// -----------------------------------------------------------------------------

fn resolve_obj_arg(
    rt: &mut Runtime<'_>,
    args: &[Arg],
    pos_name_start: usize,
) -> MacroResult<Option<ObjectId>> {
    if let Some(oe) = find_named_arg(args, "O") {
        return Ok(parse_obj_id(&rt.eval_expr(oe)?));
    }
    if let (Some(ne), Some(ce)) = (find_named_arg(args, "N"), find_named_arg(args, "C")) {
        let n = rt.eval_expr(ne)?;
        let c = rt.eval_expr(ce)?;
        return Ok(find_object_by_name_class(rt.net, &n, &c));
    }
    let pos = positional_exprs(args);
    if pos_name_start + 1 < pos.len() {
        let n = rt.eval_expr(pos[pos_name_start])?;
        let c = rt.eval_expr(pos[pos_name_start + 1])?;
        return Ok(find_object_by_name_class(rt.net, &n, &c));
    }
    Ok(rt.current_obj)
}

fn resolve_aspect_and_obj(
    rt: &mut Runtime<'_>,
    args: &[Arg],
    allow_pos_nc: bool,
) -> MacroResult<Option<(ObjectId, ObjectId, usize)>> {
    let pos = positional_exprs(args);
    let a_str = find_named_arg(args, "A")
        .map(|e| rt.eval_expr(e))
        .transpose()?;
    let an_str = find_named_arg(args, "AN")
        .or_else(|| {
            if a_str.is_none() {
                pos.first().copied()
            } else {
                None
            }
        })
        .map(|e| rt.eval_expr(e))
        .transpose()?;

    let explicit_oid = if let Some(oe) = find_named_arg(args, "O") {
        parse_obj_id(&rt.eval_expr(oe)?)
    } else if let (Some(ne), Some(ce)) = (find_named_arg(args, "N"), find_named_arg(args, "C")) {
        let n = rt.eval_expr(ne)?;
        let c = rt.eval_expr(ce)?;
        find_object_by_name_class(rt.net, &n, &c)
    } else if allow_pos_nc && pos.len() >= 3 {
        let n = rt.eval_expr(pos[1])?;
        let c = rt.eval_expr(pos[2])?;
        find_object_by_name_class(rt.net, &n, &c)
    } else if !allow_pos_nc && pos.len() >= 2 && find_named_arg(args, "AN").is_none() {
        parse_obj_id(&rt.eval_expr(pos[1])?)
    } else {
        None
    };

    let hint_obj = explicit_oid.or(rt.current_obj);
    let Some((lid, src_idx, _)) = resolve_aspect_spec(
        rt.net,
        hint_obj,
        a_str.as_deref(),
        an_str.as_deref(),
        rt.current_aspect,
    ) else {
        return Ok(None);
    };
    let Some(oid) = explicit_oid.or_else(|| effective_nav_object(rt, lid, src_idx)) else {
        return Ok(None);
    };
    Ok(Some((oid, lid, src_idx)))
}

fn resolve_link_for_mutation(rt: &mut Runtime<'_>, args: &[Arg]) -> MacroResult<Option<ObjectId>> {
    if let Some(re) = find_named_arg(args, "R") {
        let name = rt.eval_expr(re)?;
        return Ok(rt.net.link_id(name.trim()));
    }
    if let Some(rid_e) = find_named_arg(args, "RID") {
        let s = rt.eval_expr(rid_e)?;
        return Ok(parse_obj_id(&s).filter(|id| rt.net.link_def(*id).is_some()));
    }
    let a = find_named_arg(args, "A")
        .map(|e| rt.eval_expr(e))
        .transpose()?;
    let an = find_named_arg(args, "AN")
        .map(|e| rt.eval_expr(e))
        .transpose()?;
    Ok(resolve_aspect_spec(
        rt.net,
        rt.current_obj,
        a.as_deref(),
        an.as_deref(),
        rt.current_aspect,
    )
    .map(|(lid, _, _)| lid))
}

fn parse_value_for_domain(net: &Network, domain_cls: ObjectId, raw: &str) -> Value {
    let nuc = net.nucleo();
    if domain_cls == nuc.int {
        let n = raw
            .trim()
            .parse::<i64>()
            .unwrap_or_else(|_| parse_num(raw).round() as i64);
        Value::Int(n)
    } else if domain_cls == nuc.num {
        Value::Num(parse_num(raw))
    } else {
        Value::Str(raw.to_string())
    }
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
