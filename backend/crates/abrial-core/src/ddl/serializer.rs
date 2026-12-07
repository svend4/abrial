use crate::ddl::ast::{CondAtomAst, FactAst, Quantifier, TermAst, TestActionAst, TestExpectAst};
use crate::ids::{AspectType, Categ, FactId, LinkType, ObjectId};
use crate::storage::Network;
use std::collections::HashSet;

/// Selective `.AB` DDL export scope paralleling Abris `CODE`/`SAVE TYPE=ALL|STRUCT|DATA|CLA|REL`
/// (`abrisref.htm:1299-1367, 6052-6140`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportScope {
    /// Complete user database (schema + objects + facts + VR + rules).
    All,
    /// Schema & logic only (`CLASS`, `LINK`, `CATEG`, `ISA`, `VR`, `RULE`).
    Struct,
    /// Instance data only (named objects, anonymous `#id` objects, and ground facts).
    Data,
    /// Class declarations + `CATEG` + `ISA` only (`TYPE=CLA`).
    Classes,
    /// Link declarations + `VR` + `RULE` only (`TYPE=REL`).
    Links,
}

impl ExportScope {
    pub fn from_str_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "all" | "" => Some(Self::All),
            "struct" | "schema" => Some(Self::Struct),
            "data" | "facts" => Some(Self::Data),
            "cla" | "classes" | "class" => Some(Self::Classes),
            "rel" | "links" | "link" => Some(Self::Links),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Struct => "struct",
            Self::Data => "data",
            Self::Classes => "classes",
            Self::Links => "links",
        }
    }
}

/// Serializes all user-defined schema, facts, virtual associations, and production rules
/// into canonical `.AB` DDL text, automatically excluding immutable `Nucleo` descriptors (`nucleo.htm:51-55`).
pub fn export_ddl(net: &Network) -> String {
    export_ddl_scoped(net, ExportScope::All)
}

/// Serializes a chosen slice of the user database (`ExportScope`) into canonical `.AB` DDL text.
pub fn export_ddl_scoped(net: &Network, scope: ExportScope) -> String {
    let mut out = String::new();
    let nuc = net.nucleo();

    let include_classes = matches!(
        scope,
        ExportScope::All | ExportScope::Struct | ExportScope::Classes
    );
    let include_links = matches!(
        scope,
        ExportScope::All | ExportScope::Struct | ExportScope::Links
    );
    let include_data = matches!(scope, ExportScope::All | ExportScope::Data);
    let include_logic = matches!(
        scope,
        ExportScope::All | ExportScope::Struct | ExportScope::Links
    );

    let mut user_classes: Vec<_> = net.classes().filter(|c| !c.is_nucleo).collect();
    user_classes.sort_by_key(|c| c.id);
    let mut user_links: Vec<_> = net
        .links()
        .filter(|l| {
            !l.is_nucleo
                && l.ltype != LinkType::Event
                && !(l.ltype == LinkType::Prim && net.custom_primitive(&l.name).is_some())
        })
        .collect();
    user_links.sort_by_key(|l| l.id);

    // 1. User CLASS declarations
    if include_classes {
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
    }

    // 2. User LINK declarations (excluding transient auto-created Event links)
    if include_links {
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

        // 2B. User DB-stored CUSTOM_PRIMITIVE declarations (omitted when empty for classic parity)
        for cp in net.custom_primitives() {
            out.push_str(&format!("{}\n", cp.format_ddl()));
        }
    }

    // 3. Non-default CATEG and ISA facts for user classes
    if include_classes {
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
    }

    // 4 & 5. User objects and ground facts
    if include_data {
        let mut user_objs: Vec<_> = net
            .objects
            .values()
            .filter(|o| {
                !o.is_nucleo
                    && o.value.is_none()
                    && o.name.is_some()
                    && !nuc.is_meta_class(o.class_id)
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
                    && !nuc.is_meta_class(o.class_id)
            })
            .collect();
        anon_objs.sort_by_key(|o| o.id);
        for obj in anon_objs {
            if let Some(cdef) = net.class_def(obj.class_id) {
                out.push_str(&format!("#{}:{}\n", obj.id.get(), cdef.name));
            }
        }

        // 5. User facts (excluding auto-emitted reflexive Nucleo schema/AST facts and transient events).
        //    For links with a `LIST` aspect, emit facts in exact bucket order so `MOVE` reordering round-trips losslessly.
        let mut emitted_facts: HashSet<FactId> = HashSet::new();
        let mut ordered_fact_ids: Vec<FactId> = Vec::new();

        // Pre-index LIST aspect owners in a single O(|I|) scan instead of scanning per user link.
        let mut list_buckets_by_link: std::collections::HashMap<(ObjectId, usize), Vec<ObjectId>> =
            std::collections::HashMap::new();
        for &(lid, aidx, oid) in net.aspect_obj_index.keys() {
            if let Some(ldef) = net.link_def(lid) {
                if !ldef.is_nucleo
                    && ldef
                        .aspects
                        .get(aidx)
                        .is_some_and(|a| a.form.aspect_type == AspectType::List)
                {
                    list_buckets_by_link
                        .entry((lid, aidx))
                        .or_default()
                        .push(oid);
                }
            }
        }

        for l in &user_links {
            if let Some(list_idx) = l
                .aspects
                .iter()
                .position(|a| a.form.aspect_type == AspectType::List)
            {
                if let Some(mut owner_ids) = list_buckets_by_link.remove(&(l.id, list_idx)) {
                    owner_ids.sort();
                    for owner_id in owner_ids {
                        if let Some(bucket) = net.aspect_obj_index.get(&(l.id, list_idx, owner_id))
                        {
                            for &fid in bucket {
                                if let Some(f) = net.fact(fid) {
                                    if !f.is_nucleo
                                        && !f.is_event
                                        && !nuc.is_auto_reflexive_link(f.link_id)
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
        }

        let mut remaining_facts: Vec<_> = net
            .facts()
            .filter(|f| {
                !f.is_nucleo
                    && !f.is_event
                    && !nuc.is_auto_reflexive_link(f.link_id)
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
                let mut suffix = String::new();
                if let Some(tm) = net.fact_temporal(fid) {
                    if let (Some(a), Some(b)) = (tm.valid_from, tm.valid_to) {
                        suffix.push_str(&format!(" @VALID({a}..{b})"));
                    }
                    if let Some(ttl) = tm.ttl_seconds {
                        if let Some(ref ev) = tm.on_expire_event {
                            let esc = ev.replace('\\', "\\\\").replace('"', "\\\"");
                            suffix.push_str(&format!(" @TTL({ttl},{},\"{esc}\")", tm.created_at));
                        } else if tm.created_at != 0 {
                            suffix.push_str(&format!(" @TTL({ttl},{})", tm.created_at));
                        } else {
                            suffix.push_str(&format!(" @TTL({ttl})"));
                        }
                    }
                }
                if let Some(fc) = net.fact_confidence(fid) {
                    let score = (fc.factors.composite_score() * 1000.0).round() / 1000.0;
                    suffix.push_str(&format!(" @CONF({score})"));
                }
                out.push_str(&format!(
                    " {}({}){suffix}\n",
                    ldef.name,
                    formatted_args.join(",")
                ));
            }
        }
    }

    // 6. Virtual Associations (`VR`) & 7. Production Rules (`RULE`)
    if include_logic {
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

        let mut user_rules: Vec<_> = net.rules().filter(|r| !r.is_nucleo).collect();
        user_rules.sort_by_key(|r| r.id);
        for rule in user_rules {
            let mut directives = Vec::new();
            if rule.ast.priority != 0 {
                directives.push(format!("PRIORITY={}", rule.ast.priority));
            }
            if !rule.ast.enabled {
                directives.push("ENABLED=false".to_string());
            }
            if !rule.ast.require.is_empty() {
                let req: Vec<String> = rule.ast.require.iter().map(format_atom).collect();
                directives.push(format!("REQUIRE({})", req.join(", ")));
            }
            if !rule.ast.ensure.is_empty() {
                let ens: Vec<String> = rule.ast.ensure.iter().map(format_atom).collect();
                directives.push(format!("ENSURE({})", ens.join(", ")));
            }
            let header = if directives.is_empty() {
                String::new()
            } else {
                format!("{}; ", directives.join(", "))
            };
            let lhs: Vec<String> = rule.ast.lhs.iter().map(format_atom).collect();
            let alts: Vec<String> = rule
                .ast
                .alternatives
                .iter()
                .map(|alt| alt.iter().map(format_atom).collect::<Vec<_>>().join(", "))
                .collect();
            out.push_str(&format!(
                "{}:RULE({}{} => {})\n",
                rule.name,
                header,
                lhs.join(", "),
                alts.join(" | ")
            ));
        }

        // 8. Declarative embedded TEST cases (v3.5; omitted when empty for 100% classic parity)
        for tc in net.tests() {
            let mut items = Vec::new();
            for act in &tc.actions {
                match act {
                    TestActionAst::Assert(f) => {
                        items.push(format!("ASSERT({})", format_fact_ast(f)))
                    }
                    TestActionAst::Event(f) => items.push(format!("EVENT({})", format_fact_ast(f))),
                    TestActionAst::Retract(f) => {
                        items.push(format!("RETRACT({})", format_fact_ast(f)))
                    }
                }
            }
            for exp in &tc.expects {
                match exp {
                    TestExpectAst::QueryNonEmpty(a) => {
                        items.push(format!("EXPECT({})", format_atom(a)))
                    }
                    TestExpectAst::QueryEmpty(a) => {
                        items.push(format!("EXPECT_EMPTY({})", format_atom(a)))
                    }
                    TestExpectAst::Rollback => items.push("EXPECT_ROLLBACK".to_string()),
                }
            }
            out.push_str(&format!("{}:TEST({})\n", tc.name, items.join(", ")));
        }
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

fn format_args_with_roles(args: &[TermAst], roles: &[Option<String>]) -> String {
    args.iter()
        .enumerate()
        .map(|(i, t)| {
            let ts = format_term(t);
            match roles.get(i).and_then(|r| r.as_deref()) {
                Some(role) => format!("{role}={ts}"),
                None => ts,
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn format_fact_ast(f: &FactAst) -> String {
    format!(
        "{}({})",
        f.rel_name,
        format_args_with_roles(&f.args, &f.arg_roles)
    )
}

fn format_atom(atom: &CondAtomAst) -> String {
    let q = match atom.quantifier {
        Quantifier::None => "",
        Quantifier::Neg => "~",
        Quantifier::Once => "^",
        Quantifier::Rep => "@",
    };
    format!(
        "{q}{}({})",
        atom.rel_name,
        format_args_with_roles(&atom.args, &atom.arg_roles)
    )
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
            let esc = s
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('\n', "\\n")
                .replace('\r', "\\r")
                .replace('\t', "\\t");
            format!("\"{esc}\"")
        }
        TermAst::StructId {
            id,
            class_qualifier,
        } => match class_qualifier {
            Some(cls) => format!("#{id}:{cls}"),
            None => format!("#{id}"),
        },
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
