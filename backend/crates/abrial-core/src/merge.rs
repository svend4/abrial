//! Semantic (logical) 3-way merge of Abrial knowledge networks (`B4`, `B-4`).
//!
//! Operates on semantic entities (classes, links, `ISA`/`CATEG`, `VR`, `RULE`, `TEST`, named objects,
//! and canonical fact tuples) rather than raw text lines, detecting `UniqSlotConflict`,
//! `ModifyDeleteConflict`, `SchemaConflict`, and `RuleInvariantConflict`.

use crate::ddl::{export_ddl, load_ddl};
use crate::error::AbrialResult;
use crate::ids::{AspectType, Categ, LinkType, ObjectId};
use crate::storage::Network;
use std::collections::{BTreeMap, BTreeSet};

/// Conflict resolution strategy for `three_way_merge`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeStrategy {
    /// Fail without producing a merged network if any semantic conflict occurs.
    Strict,
    /// Prefer `ours` on conflicting entities/slots.
    Ours,
    /// Prefer `theirs` on conflicting entities/slots.
    Theirs,
}

impl MergeStrategy {
    pub fn from_str_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "strict" | "" => Some(Self::Strict),
            "ours" => Some(Self::Ours),
            "theirs" => Some(Self::Theirs),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Strict => "strict",
            Self::Ours => "ours",
            Self::Theirs => "theirs",
        }
    }
}

/// Classification of semantic 3-way merge conflicts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeConflictKind {
    UniqSlotConflict,
    ModifyDeleteConflict,
    SchemaConflict,
    RuleInvariantConflict,
}

impl MergeConflictKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UniqSlotConflict => "UniqSlotConflict",
            Self::ModifyDeleteConflict => "ModifyDeleteConflict",
            Self::SchemaConflict => "SchemaConflict",
            Self::RuleInvariantConflict => "RuleInvariantConflict",
        }
    }
}

/// One semantic conflict encountered during `three_way_merge`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeConflict {
    pub kind: MergeConflictKind,
    pub entity: String,
    pub detail: String,
    pub ours_value: Option<String>,
    pub theirs_value: Option<String>,
    pub resolved_by: Option<String>,
}

/// Summary statistics for a semantic 3-way merge.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MergeStats {
    pub classes_merged: usize,
    pub links_merged: usize,
    pub objects_merged: usize,
    pub facts_merged: usize,
    pub associations_merged: usize,
    pub rules_merged: usize,
    pub tests_merged: usize,
}

/// Result of `three_way_merge`.
#[derive(Debug, Clone)]
pub struct MergeReport {
    pub ok: bool,
    pub dry_run: bool,
    pub strategy: MergeStrategy,
    pub conflicts: Vec<MergeConflict>,
    pub stats: MergeStats,
    pub merged_ddl: Option<String>,
    pub merged_network: Option<Network>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ClassSnap {
    decl_line: String,
    categ: Categ,
    parents: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LinkSnap {
    decl_line: String,
    uniq_entity_slots: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct FactSnap {
    rel_name: String,
    args_key: Vec<String>,
    ddl_line: String,
}

struct SemanticSnap {
    classes: BTreeMap<String, ClassSnap>,
    links: BTreeMap<String, LinkSnap>,
    objects: BTreeMap<String, String>, // key `(display:class)` -> ddl line
    facts: BTreeSet<FactSnap>,
    associations: BTreeMap<String, BTreeSet<String>>, // link_name -> clause lines
    rules: BTreeMap<String, String>,                  // rule_name -> ddl line
    tests: BTreeMap<String, String>,                  // test_name -> ddl line
}

fn snapshot_network(net: &Network) -> SemanticSnap {
    let nuc = net.nucleo();
    let mut classes = BTreeMap::new();
    let mut links = BTreeMap::new();
    let mut objects = BTreeMap::new();
    let mut facts = BTreeSet::new();
    let mut associations: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut rules = BTreeMap::new();
    let mut tests = BTreeMap::new();

    for c in net.classes().filter(|c| !c.is_nucleo) {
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
        let decl_line = format!("{}:CLASS({})", c.name, parts.join(","));
        let parents: BTreeSet<String> = c
            .parents
            .iter()
            .filter_map(|&pid| net.class_def(pid).map(|p| p.name.clone()))
            .collect();
        classes.insert(
            c.name.clone(),
            ClassSnap {
                decl_line,
                categ: c.categ,
                parents,
            },
        );
    }

    for l in net
        .links()
        .filter(|l| !l.is_nucleo && l.ltype != LinkType::Event)
    {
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
        let decl_line = format!("{}:LINK({})", l.name, parts.join(","));
        let uniq_entity_slots = l
            .aspects
            .iter()
            .enumerate()
            .filter_map(|(i, a)| {
                let dom_is_val = net
                    .class_def(a.form.domain_class)
                    .is_some_and(|c| c.categ == Categ::Value);
                if a.form.aspect_type == AspectType::Uniq && !dom_is_val {
                    Some(i)
                } else {
                    None
                }
            })
            .collect();
        links.insert(
            l.name.clone(),
            LinkSnap {
                decl_line,
                uniq_entity_slots,
            },
        );
    }

    for obj in net.objects.values() {
        if obj.is_nucleo || obj.value.is_some() || nuc.is_meta_class(obj.class_id) {
            continue;
        }
        if let Some(cdef) = net.class_def(obj.class_id) {
            let line = if obj.name.is_some() {
                format!("{}:{}", net.display_object(obj.id), cdef.name)
            } else {
                format!("#{}:{}", obj.id.get(), cdef.name)
            };
            objects.insert(line.clone(), line);
        }
    }

    for f in net.facts() {
        if f.is_nucleo || f.is_event || nuc.is_auto_reflexive_link(f.link_id) {
            continue;
        }
        let Some(ldef) = net.link_def(f.link_id) else {
            continue;
        };
        let mut args_key = Vec::with_capacity(f.args.len());
        let mut ddl_args = Vec::with_capacity(f.args.len());
        for (idx, &oid) in f.args.iter().enumerate() {
            let is_poly = ldef.aspects[idx].form.is_poly;
            let (ckey, darg) = canonical_arg(net, oid, is_poly);
            args_key.push(ckey);
            ddl_args.push(darg);
        }
        let ddl_line = format!(" {}({})", ldef.name, ddl_args.join(","));
        facts.insert(FactSnap {
            rel_name: ldef.name.clone(),
            args_key,
            ddl_line,
        });
    }

    // Reuse canonical serializer for VR clauses, RULEs, and TESTs so syntax stays 100% uniform.
    let exported = export_ddl(net);
    for line in exported.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(idx) = trimmed.find(":RULE(") {
            let rname = trimmed[..idx].trim().to_string();
            rules.insert(rname, trimmed.to_string());
        } else if let Some(idx) = trimmed.find(":TEST(") {
            let tname = trimmed[..idx].trim().to_string();
            tests.insert(tname, trimmed.to_string());
        } else if trimmed.contains(":-") && trimmed.ends_with('.') {
            if let Some(pidx) = trimmed.find('(') {
                let vname = trimmed[..pidx].trim().to_string();
                associations
                    .entry(vname)
                    .or_default()
                    .insert(trimmed.to_string());
            }
        }
    }

    SemanticSnap {
        classes,
        links,
        objects,
        facts,
        associations,
        rules,
        tests,
    }
}

fn canonical_arg(net: &Network, oid: ObjectId, is_poly: bool) -> (String, String) {
    let Some(obj) = net.object(oid) else {
        let s = format!("{oid}");
        return (s.clone(), s);
    };
    if let Some(ref val) = obj.value {
        let s = val.format_ddl();
        return (format!("VAL:{s}"), s);
    }
    let cname = net
        .class_def(obj.class_id)
        .map(|c| c.name.as_str())
        .unwrap_or("TOBJ");
    if obj.name.is_none() {
        let s = format!("#{}", oid.get());
        return (format!("ANON:{cname}:{s}"), s);
    }
    let display = net.display_object(oid);
    let ddl = if is_poly {
        format!("{display}:{cname}")
    } else {
        display.clone()
    };
    (format!("OBJ:{cname}:{display}"), ddl)
}

/// Performs a logical 3-way semantic merge of `ours` and `theirs` relative to common ancestor `base`.
pub fn three_way_merge(
    base: &Network,
    ours: &Network,
    theirs: &Network,
    strategy: MergeStrategy,
    dry_run: bool,
) -> AbrialResult<MergeReport> {
    let sb = snapshot_network(base);
    let so = snapshot_network(ours);
    let st = snapshot_network(theirs);

    let mut conflicts: Vec<MergeConflict> = Vec::new();

    // 1. Merge classes
    let merged_classes = merge_map(
        "CLASS",
        &sb.classes,
        &so.classes,
        &st.classes,
        strategy,
        |c| format!("{} (CATEG={})", c.decl_line, c.categ),
        &mut conflicts,
    );

    // 2. Merge links
    let merged_links = merge_map(
        "LINK",
        &sb.links,
        &so.links,
        &st.links,
        strategy,
        |l| l.decl_line.clone(),
        &mut conflicts,
    );

    // 3. Merge objects
    let merged_objects = merge_set(&sb.objects, &so.objects, &st.objects);

    // 4. Merge VR associations, RULEs, and TESTs
    let merged_associations = merge_map(
        "VR",
        &sb.associations,
        &so.associations,
        &st.associations,
        strategy,
        |s| s.iter().cloned().collect::<Vec<_>>().join(" | "),
        &mut conflicts,
    );
    let merged_rules = merge_map(
        "RULE",
        &sb.rules,
        &so.rules,
        &st.rules,
        strategy,
        |s| s.clone(),
        &mut conflicts,
    );
    let merged_tests = merge_map(
        "TEST",
        &sb.tests,
        &so.tests,
        &st.tests,
        strategy,
        |s| s.clone(),
        &mut conflicts,
    );

    // 5. Merge facts with semantic UNIQ-slot & modify-delete conflict detection!
    let mut merged_facts: BTreeSet<FactSnap> = BTreeSet::new();
    let mut handled_facts: BTreeSet<FactSnap> = BTreeSet::new();

    // Index UNIQ-slot facts by `(rel_name, slot_idx, entity_key)`
    type UniqKey = (String, usize, String);
    let index_uniq = |snap: &SemanticSnap, links_ref: &BTreeMap<String, LinkSnap>| {
        let mut map: BTreeMap<UniqKey, FactSnap> = BTreeMap::new();
        for f in &snap.facts {
            if let Some(ls) = links_ref.get(&f.rel_name) {
                for &slot_idx in &ls.uniq_entity_slots {
                    if let Some(ent_key) = f.args_key.get(slot_idx) {
                        map.insert((f.rel_name.clone(), slot_idx, ent_key.clone()), f.clone());
                    }
                }
            }
        }
        map
    };

    let ub = index_uniq(&sb, &merged_links);
    let uo = index_uniq(&so, &merged_links);
    let ut = index_uniq(&st, &merged_links);
    let all_ukeys: BTreeSet<UniqKey> = ub
        .keys()
        .chain(uo.keys())
        .chain(ut.keys())
        .cloned()
        .collect();

    for uk in all_ukeys {
        let fb = ub.get(&uk);
        let fo = uo.get(&uk);
        let ft = ut.get(&uk);
        if let Some(f) = fb {
            handled_facts.insert(f.clone());
        }
        if let Some(f) = fo {
            handled_facts.insert(f.clone());
        }
        if let Some(f) = ft {
            handled_facts.insert(f.clone());
        }

        match (fb, fo, ft) {
            (_, Some(o), Some(t)) if o == t => {
                merged_facts.insert(o.clone());
            }
            (b, o, t) if o == b => {
                if let Some(tf) = t {
                    merged_facts.insert(tf.clone());
                }
            }
            (b, o, t) if t == b => {
                if let Some(of) = o {
                    merged_facts.insert(of.clone());
                }
            }
            (Some(_), Some(o), None) => {
                let resolved_by = match strategy {
                    MergeStrategy::Strict => None,
                    MergeStrategy::Ours => {
                        merged_facts.insert(o.clone());
                        Some("ours".to_string())
                    }
                    MergeStrategy::Theirs => Some("theirs".to_string()),
                };
                conflicts.push(MergeConflict {
                    kind: MergeConflictKind::ModifyDeleteConflict,
                    entity: format!("{}[slot {}] {}", uk.0, uk.1, uk.2),
                    detail: format!(
                        "ours modified '{}' while theirs deleted it",
                        o.ddl_line.trim()
                    ),
                    ours_value: Some(o.ddl_line.trim().to_string()),
                    theirs_value: None,
                    resolved_by,
                });
            }
            (Some(_), None, Some(t)) => {
                let resolved_by = match strategy {
                    MergeStrategy::Strict => None,
                    MergeStrategy::Ours => Some("ours".to_string()),
                    MergeStrategy::Theirs => {
                        merged_facts.insert(t.clone());
                        Some("theirs".to_string())
                    }
                };
                conflicts.push(MergeConflict {
                    kind: MergeConflictKind::ModifyDeleteConflict,
                    entity: format!("{}[slot {}] {}", uk.0, uk.1, uk.2),
                    detail: format!("ours deleted while theirs modified '{}'", t.ddl_line.trim()),
                    ours_value: None,
                    theirs_value: Some(t.ddl_line.trim().to_string()),
                    resolved_by,
                });
            }
            (_, Some(o), Some(t)) => {
                let resolved_by = match strategy {
                    MergeStrategy::Strict => None,
                    MergeStrategy::Ours => {
                        merged_facts.insert(o.clone());
                        Some("ours".to_string())
                    }
                    MergeStrategy::Theirs => {
                        merged_facts.insert(t.clone());
                        Some("theirs".to_string())
                    }
                };
                conflicts.push(MergeConflict {
                    kind: MergeConflictKind::UniqSlotConflict,
                    entity: format!("{}[slot {}] {}", uk.0, uk.1, uk.2),
                    detail: format!(
                        "concurrent writes to UNIQ slot: ours='{}' vs theirs='{}'",
                        o.ddl_line.trim(),
                        t.ddl_line.trim()
                    ),
                    ours_value: Some(o.ddl_line.trim().to_string()),
                    theirs_value: Some(t.ddl_line.trim().to_string()),
                    resolved_by,
                });
            }
            _ => {}
        }
    }

    // Merge non-UNIQ / SET / LIST facts via 3-way set merge.
    let all_facts: BTreeSet<FactSnap> = sb
        .facts
        .iter()
        .chain(so.facts.iter())
        .chain(st.facts.iter())
        .cloned()
        .collect();
    for f in all_facts {
        if handled_facts.contains(&f) {
            continue;
        }
        let in_b = sb.facts.contains(&f);
        let in_o = so.facts.contains(&f);
        let in_t = st.facts.contains(&f);
        let keep = match (in_b, in_o, in_t) {
            (true, true, true) => true,
            (true, false, _) | (true, _, false) => false,
            (false, true, _) | (false, _, true) => true,
            (false, false, false) => false,
        };
        if keep {
            merged_facts.insert(f);
        }
    }

    let stats = MergeStats {
        classes_merged: merged_classes.len(),
        links_merged: merged_links.len(),
        objects_merged: merged_objects.len(),
        facts_merged: merged_facts.len(),
        associations_merged: merged_associations.len(),
        rules_merged: merged_rules.len(),
        tests_merged: merged_tests.len(),
    };

    let has_unresolved = conflicts.iter().any(|c| c.resolved_by.is_none());
    if has_unresolved {
        return Ok(MergeReport {
            ok: false,
            dry_run,
            strategy,
            conflicts,
            stats,
            merged_ddl: None,
            merged_network: None,
        });
    }

    // 6. Materialize merged DDL and verify schema/KEY/UNIQ/invariant integrity on a fresh Network!
    let mut ddl = String::new();
    for c in merged_classes.values() {
        ddl.push_str(&c.decl_line);
        ddl.push('\n');
    }
    for l in merged_links.values() {
        ddl.push_str(&l.decl_line);
        ddl.push('\n');
    }
    for (cname, c) in &merged_classes {
        if c.categ != Categ::Item {
            ddl.push_str(&format!(" CATEG({cname},{})\n", c.categ));
        }
        for p in &c.parents {
            ddl.push_str(&format!(" ISA({cname},{p})\n"));
        }
    }
    for obj_line in &merged_objects {
        ddl.push_str(obj_line);
        ddl.push('\n');
    }
    for f in &merged_facts {
        if merged_links.contains_key(&f.rel_name) {
            ddl.push_str(&f.ddl_line);
            ddl.push('\n');
        }
    }
    for clauses in merged_associations.values() {
        for cl in clauses {
            ddl.push_str(cl);
            ddl.push('\n');
        }
    }
    for rline in merged_rules.values() {
        ddl.push_str(rline);
        ddl.push('\n');
    }
    for tline in merged_tests.values() {
        ddl.push_str(tline);
        ddl.push('\n');
    }

    let mut merged_net = Network::with_config(ours.config())?;
    if let Err(err) = load_ddl(&mut merged_net, &ddl, false) {
        conflicts.push(MergeConflict {
            kind: MergeConflictKind::RuleInvariantConflict,
            entity: "merged_network".to_string(),
            detail: format!("Merged network failed integrity validation: {err}"),
            ours_value: None,
            theirs_value: None,
            resolved_by: None,
        });
        return Ok(MergeReport {
            ok: false,
            dry_run,
            strategy,
            conflicts,
            stats,
            merged_ddl: None,
            merged_network: None,
        });
    }

    // Verify embedded TEST cases (if any exist) on the merged network when running in Strict mode.
    if strategy == MergeStrategy::Strict && merged_net.tests().next().is_some() {
        let suite = merged_net.run_tests();
        for res in suite.results {
            if !res.passed {
                conflicts.push(MergeConflict {
                    kind: MergeConflictKind::RuleInvariantConflict,
                    entity: format!("TEST:{}", res.name),
                    detail: format!(
                        "Embedded test '{}' failed after merge: {}",
                        res.name, res.message
                    ),
                    ours_value: None,
                    theirs_value: None,
                    resolved_by: None,
                });
            }
        }
        if conflicts.iter().any(|c| c.resolved_by.is_none()) {
            return Ok(MergeReport {
                ok: false,
                dry_run,
                strategy,
                conflicts,
                stats,
                merged_ddl: None,
                merged_network: None,
            });
        }
    }

    let canonical_ddl = export_ddl(&merged_net);
    Ok(MergeReport {
        ok: true,
        dry_run,
        strategy,
        conflicts,
        stats,
        merged_ddl: Some(canonical_ddl),
        merged_network: if dry_run { None } else { Some(merged_net) },
    })
}

fn merge_map<V, F>(
    kind_label: &str,
    base: &BTreeMap<String, V>,
    ours: &BTreeMap<String, V>,
    theirs: &BTreeMap<String, V>,
    strategy: MergeStrategy,
    fmt: F,
    conflicts: &mut Vec<MergeConflict>,
) -> BTreeMap<String, V>
where
    V: Clone + PartialEq,
    F: Fn(&V) -> String,
{
    let keys: BTreeSet<String> = base
        .keys()
        .chain(ours.keys())
        .chain(theirs.keys())
        .cloned()
        .collect();
    let mut out = BTreeMap::new();

    for key in keys {
        let b = base.get(&key);
        let o = ours.get(&key);
        let t = theirs.get(&key);

        match (b, o, t) {
            (_, Some(ov), Some(tv)) if ov == tv => {
                out.insert(key, ov.clone());
            }
            (bv, ov, tv) if ov == bv => {
                if let Some(v) = tv {
                    out.insert(key, v.clone());
                }
            }
            (bv, ov, tv) if tv == bv => {
                if let Some(v) = ov {
                    out.insert(key, v.clone());
                }
            }
            (Some(_), Some(ov), None) => {
                let resolved_by = match strategy {
                    MergeStrategy::Strict => None,
                    MergeStrategy::Ours => {
                        out.insert(key.clone(), ov.clone());
                        Some("ours".to_string())
                    }
                    MergeStrategy::Theirs => Some("theirs".to_string()),
                };
                conflicts.push(MergeConflict {
                    kind: MergeConflictKind::ModifyDeleteConflict,
                    entity: format!("{kind_label}:{key}"),
                    detail: format!("ours modified {kind_label} '{key}' while theirs deleted it"),
                    ours_value: Some(fmt(ov)),
                    theirs_value: None,
                    resolved_by,
                });
            }
            (Some(_), None, Some(tv)) => {
                let resolved_by = match strategy {
                    MergeStrategy::Strict => None,
                    MergeStrategy::Ours => Some("ours".to_string()),
                    MergeStrategy::Theirs => {
                        out.insert(key.clone(), tv.clone());
                        Some("theirs".to_string())
                    }
                };
                conflicts.push(MergeConflict {
                    kind: MergeConflictKind::ModifyDeleteConflict,
                    entity: format!("{kind_label}:{key}"),
                    detail: format!("ours deleted {kind_label} '{key}' while theirs modified it"),
                    ours_value: None,
                    theirs_value: Some(fmt(tv)),
                    resolved_by,
                });
            }
            (_, Some(ov), Some(tv)) => {
                let resolved_by = match strategy {
                    MergeStrategy::Strict => None,
                    MergeStrategy::Ours => {
                        out.insert(key.clone(), ov.clone());
                        Some("ours".to_string())
                    }
                    MergeStrategy::Theirs => {
                        out.insert(key.clone(), tv.clone());
                        Some("theirs".to_string())
                    }
                };
                conflicts.push(MergeConflict {
                    kind: MergeConflictKind::SchemaConflict,
                    entity: format!("{kind_label}:{key}"),
                    detail: format!("both branches diverged on {kind_label} '{key}'"),
                    ours_value: Some(fmt(ov)),
                    theirs_value: Some(fmt(tv)),
                    resolved_by,
                });
            }
            _ => {}
        }
    }
    out
}

fn merge_set(
    base: &BTreeMap<String, String>,
    ours: &BTreeMap<String, String>,
    theirs: &BTreeMap<String, String>,
) -> Vec<String> {
    let keys: BTreeSet<String> = base
        .keys()
        .chain(ours.keys())
        .chain(theirs.keys())
        .cloned()
        .collect();
    let mut out = Vec::new();
    for k in keys {
        let in_b = base.contains_key(&k);
        let in_o = ours.contains_key(&k);
        let in_t = theirs.contains_key(&k);
        let keep = match (in_b, in_o, in_t) {
            (true, true, true) => true,
            (true, false, _) | (true, _, false) => false,
            (false, true, _) | (false, _, true) => true,
            (false, false, false) => false,
        };
        if keep {
            out.push(k);
        }
    }
    out
}
