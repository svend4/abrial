use crate::ddl::ast::{CondAtomAst, Quantifier, TermAst};
use crate::ids::{AspectType, Categ, FactId, LinkType, ObjectId};
use crate::storage::Network;
use std::collections::HashSet;

/// Serializes all user-defined schema, facts, virtual associations, and production rules
/// into canonical `.AB` DDL text, automatically excluding immutable `Nucleo` descriptors (`nucleo.htm:51-55`).
pub fn export_ddl(net: &Network) -> String {
    let mut out = String::new();
    let nuc = net.nucleo();

    // 1. User CLASS declarations
    let mut user_classes: Vec<_> = net.classes().filter(|c| !c.is_nucleo).collect();
    user_classes.sort_by_key(|c| c.id);
    for c in &user_classes {
        let mut parts: Vec<String> = c
            .columns
            .iter()
            .map(|col| {
                if col.link_name.is_empty() {
                    col.aspect_name.clone()
                } else {
                    format!("{}\\{}", col.link_name, col.aspect_name)
                }
            })
            .collect();
        if let Some(ref g) = c.genlk_name {
            parts.push(format!("GENLK={g}"));
        }
        out.push_str(&format!("{}:CLASS({})\n", c.name, parts.join(",")));
    }

    // 2. User LINK declarations (excluding transient auto-created Event links)
    let mut user_links: Vec<_> = net
        .links()
        .filter(|l| !l.is_nucleo && l.ltype != LinkType::Event)
        .collect();
    user_links.sort_by_key(|l| l.id);
    for l in &user_links {
        let mut parts: Vec<String> = l
            .aspects
            .iter()
            .map(|a| {
                let params = if a.param_names.is_empty() {
                    String::new()
                } else {
                    format!("({})", a.param_names.join(","))
                };
                format!("{}{}:{}", a.name, params, a.form.format_ddl())
            })
            .collect();
        for key in &l.keys {
            let names: Vec<String> = key
                .iter()
                .filter_map(|&idx| l.aspects.get(idx).map(|a| a.name.clone()))
                .collect();
            if !names.is_empty() {
                parts.push(format!("KEY({})", names.join(",")));
            }
        }
        out.push_str(&format!("{}:LINK({})\n", l.name, parts.join(",")));
    }

    // 3. Non-default CATEG and ISA facts for user classes
    for c in &user_classes {
        if c.categ != Categ::Item {
            out.push_str(&format!(" CATEG({},{})\n", c.name, c.categ));
        }
        for &p in &c.parents {
            if let Some(pdef) = net.class_def(p) {
                out.push_str(&format!(" ISA({},{})\n", c.name, pdef.name));
            }
        }
    }

    // 4A. Explicit user named objects (excluding class/link/slot/rule descriptors and values)
    let mut user_objs: Vec<_> = net
        .objects
        .values()
        .filter(|o| {
            !o.is_nucleo
                && o.value.is_none()
                && o.name.is_some()
                && o.class_id != nuc.class
                && o.class_id != nuc.link
                && o.class_id != nuc.slot
                && o.class_id != nuc.rule
        })
        .collect();
    user_objs.sort_by_key(|o| o.id);
    for obj in user_objs {
        if let Some(cdef) = net.class_def(obj.class_id) {
            out.push_str(&format!("{}:{}\n", net.display_object(obj.id), cdef.name));
        }
    }

    // 4B. Anonymous user DATA/STRUCT objects (`#id:Class`)
    let mut anon_objs: Vec<_> = net
        .objects
        .values()
        .filter(|o| {
            !o.is_nucleo
                && o.value.is_none()
                && o.name.is_none()
                && o.class_id != nuc.class
                && o.class_id != nuc.link
                && o.class_id != nuc.slot
                && o.class_id != nuc.rule
        })
        .collect();
    anon_objs.sort_by_key(|o| o.id);
    for obj in anon_objs {
        if let Some(cdef) = net.class_def(obj.class_id) {
            out.push_str(&format!("#{}:{}\n", obj.id.get(), cdef.name));
        }
    }

    // 5. User facts (excluding auto-emitted reflexive Nucleo schema facts and transient events).
    //    For links with a `LIST` aspect, emit facts in exact bucket order so `MOVE` reordering round-trips losslessly.
    let skip_reflexive = [
        nuc.rel_categ,
        nuc.rel_isa,
        nuc.rel_ltype,
        nuc.rel_sl_lk,
        nuc.rel_domain,
        nuc.rel_atype,
        nuc.rel_hold,
        nuc.rel_sour,
        nuc.rel_poly,
        nuc.rel_local,
        nuc.rel_genlk,
    ];
    let mut emitted_facts: HashSet<FactId> = HashSet::new();
    let mut ordered_fact_ids: Vec<FactId> = Vec::new();

    for l in &user_links {
        if let Some(list_idx) = l
            .aspects
            .iter()
            .position(|a| a.form.aspect_type == AspectType::List)
        {
            let mut owner_ids: Vec<ObjectId> = net
                .aspect_obj_index
                .keys()
                .filter(|&&(lid, aidx, _)| lid == l.id && aidx == list_idx)
                .map(|&(_, _, oid)| oid)
                .collect();
            owner_ids.sort();
            for owner_id in owner_ids {
                if let Some(bucket) = net.aspect_obj_index.get(&(l.id, list_idx, owner_id)) {
                    for &fid in bucket {
                        if let Some(f) = net.fact(fid) {
                            if !f.is_nucleo
                                && !f.is_event
                                && !skip_reflexive.contains(&f.link_id)
                                && emitted_facts.insert(fid)
                            {
                                ordered_fact_ids.push(fid);
                            }
                        }
                    }
                }
            }
        }
    }

    let mut remaining_facts: Vec<_> = net
        .facts()
        .filter(|f| {
            !f.is_nucleo
                && !f.is_event
                && !skip_reflexive.contains(&f.link_id)
                && !emitted_facts.contains(&f.id)
        })
        .collect();
    remaining_facts.sort_by_key(|f| f.id);
    for f in remaining_facts {
        ordered_fact_ids.push(f.id);
    }

    for fid in ordered_fact_ids {
        let Some(f) = net.fact(fid) else {
            continue;
        };
        if let Some(ldef) = net.link_def(f.link_id) {
            let formatted_args: Vec<String> = f
                .args
                .iter()
                .enumerate()
                .map(|(idx, &oid)| format_fact_arg(net, oid, ldef.aspects[idx].form.is_poly))
                .collect();
            out.push_str(&format!(" {}({})\n", ldef.name, formatted_args.join(",")));
        }
    }

    // 6. Virtual Associations (`VR`)
    for assoc in net.associations() {
        for clause in &assoc.clauses {
            let head: Vec<String> = clause.head_args.iter().map(format_term).collect();
            let body: Vec<String> = clause.body.iter().map(format_atom).collect();
            out.push_str(&format!(
                "{}({}) :- {}.\n",
                clause.rel_name,
                head.join(","),
                body.join(", ")
            ));
        }
    }

    // 7. Production Rules (`RULE`)
    let mut user_rules: Vec<_> = net.rules().filter(|r| !r.is_nucleo).collect();
    user_rules.sort_by_key(|r| r.id);
    for rule in user_rules {
        let lhs: Vec<String> = rule.ast.lhs.iter().map(format_atom).collect();
        let alts: Vec<String> = rule
            .ast
            .alternatives
            .iter()
            .map(|alt| alt.iter().map(format_atom).collect::<Vec<_>>().join(", "))
            .collect();
        out.push_str(&format!(
            "{}:RULE({} => {})\n",
            rule.name,
            lhs.join(", "),
            alts.join(" | ")
        ));
    }

    out
}

fn format_fact_arg(net: &Network, oid: ObjectId, is_poly: bool) -> String {
    let Some(obj) = net.object(oid) else {
        return format!("{oid}");
    };
    if let Some(ref val) = obj.value {
        return val.format_ddl();
    }
    if obj.name.is_none() {
        return format!("#{}", oid.get());
    }
    let display = net.display_object(oid);
    if is_poly {
        if let Some(cdef) = net.class_def(obj.class_id) {
            return format!("{display}:{}", cdef.name);
        }
    }
    display
}

fn format_atom(atom: &CondAtomAst) -> String {
    let q = match atom.quantifier {
        Quantifier::None => "",
        Quantifier::Neg => "~",
        Quantifier::Once => "^",
        Quantifier::Rep => "@",
    };
    let args: Vec<String> = atom.args.iter().map(format_term).collect();
    format!("{q}{}({})", atom.rel_name, args.join(","))
}

fn format_term(term: &TermAst) -> String {
    match term {
        TermAst::Int(i) => i.to_string(),
        TermAst::Num(n) => {
            let s = format!("{n}");
            if s.contains('.') {
                s
            } else {
                format!("{s}.0")
            }
        }
        TermAst::Str(s) => {
            let esc = s.replace('\\', "\\\\").replace('"', "\\\"");
            format!("\"{esc}\"")
        }
        TermAst::StructId(id) => format!("#{id}"),
        TermAst::Ident {
            path,
            class_qualifier,
        } => {
            let joined = path.join("\\");
            if let Some(cls) = class_qualifier {
                format!("{joined}:{cls}")
            } else {
                joined
            }
        }
    }
}
