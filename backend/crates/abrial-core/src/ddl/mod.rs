pub mod ast;
pub mod lexer;
pub mod parser;
pub mod serializer;

use crate::ddl::ast::{FactAst, Statement, TermAst};
use crate::error::{AbrialError, AbrialResult};
use crate::ids::{Categ, LinkType, ObjectId, Value};
use crate::schema::ClassColumnSpec;
use crate::storage::{AspectInput, Network};
use std::collections::HashMap;

pub use parser::{parse_ddl, parse_query_atom};
pub use serializer::{export_ddl, export_ddl_scoped, ExportScope};

/// Statistics returned after loading a `.AB` DDL source into a `Network`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LoadReport {
    pub classes_loaded: usize,
    pub links_loaded: usize,
    pub objects_loaded: usize,
    pub facts_loaded: usize,
    pub associations_loaded: usize,
    pub rules_loaded: usize,
}

/// Loads a `.AB` DDL source into `net` using Abrial's two-pass resolution:
/// - Pass 1: `CLASS`, `LINK`, `GENLK` forward links, and metamodel `CATEG`/`ISA` facts.
/// - Pass 2: explicit `Object` declarations, domain `Fact`s, virtual `Association` clauses, and `Rule`s.
///
/// If `run_rules` is `true`, user facts are loaded through the transactional production rule engine
/// after all rules have been registered.
pub fn load_ddl(net: &mut Network, source: &str, run_rules: bool) -> AbrialResult<LoadReport> {
    let stmts = parse_ddl(source)?;
    load_statements(net, &stmts, run_rules)
}

pub fn load_statements(
    net: &mut Network,
    stmts: &[Statement],
    run_rules: bool,
) -> AbrialResult<LoadReport> {
    let mut report = LoadReport::default();

    // -----------------------------------------------------------------
    // Pass 1A: Register explicit CLASS declarations
    // -----------------------------------------------------------------
    for stmt in stmts {
        if let Statement::ClassDecl(c) = stmt {
            let cols = c
                .columns
                .iter()
                .map(|(l, a)| ClassColumnSpec {
                    link_name: l.clone(),
                    aspect_name: a.clone(),
                })
                .collect();
            net.define_class(&c.name, cols, c.genlk.clone())?;
            report.classes_loaded += 1;
        }
    }

    // -----------------------------------------------------------------
    // Pass 1B: Register LINK declarations (auto-creating implicit domain classes per `class1.AB`)
    // -----------------------------------------------------------------
    for stmt in stmts {
        if let Statement::LinkDecl(l) = stmt {
            let mut aspects = Vec::with_capacity(l.aspects.len());
            for a in &l.aspects {
                let dom_id = net.ensure_class(&a.domain_name)?;
                aspects.push(AspectInput {
                    name: a.name.clone(),
                    param_names: a.param_names.clone(),
                    aspect_type: a.aspect_type,
                    hold: a.hold,
                    is_ref: a.is_ref,
                    is_source: a.is_source,
                    domain_class: dom_id,
                });
            }
            net.define_link(&l.name, LinkType::Real, aspects, l.keys.clone())?;
            report.links_loaded += 1;
        }
    }

    // -----------------------------------------------------------------
    // Pass 1C: Resolve forward `GENLK=RelName` references
    // -----------------------------------------------------------------
    net.resolve_genlk_links()?;

    // -----------------------------------------------------------------
    // Pass 1D: Apply metamodel `CATEG(...)` and `ISA(...)` facts before user data
    // -----------------------------------------------------------------
    let mut data_facts: Vec<&FactAst> = Vec::new();
    for stmt in stmts {
        if let Statement::Fact(f) = stmt {
            match f.rel_name.as_str() {
                "CATEG" => {
                    apply_categ_fact(net, f)?;
                    report.facts_loaded += 1;
                }
                "ISA" => {
                    apply_isa_fact(net, f)?;
                    report.facts_loaded += 1;
                }
                "GENLK" => {
                    apply_genlk_fact(net, f)?;
                    report.facts_loaded += 1;
                }
                _ => data_facts.push(f),
            }
        }
    }

    // -----------------------------------------------------------------
    // Pass 2A: Explicit Object declarations (`Obj:Class`, `A\B:Class`, `#id:Class`)
    // -----------------------------------------------------------------
    let mut struct_id_map: HashMap<u64, ObjectId> = HashMap::new();
    for stmt in stmts {
        match stmt {
            Statement::ObjectDecl(o) => {
                let cid = net.ensure_class(&o.class_name)?;
                net.resolve_or_create_path(&o.path, cid)?;
                report.objects_loaded += 1;
            }
            Statement::StructDecl(s) => {
                let cid = net.ensure_class(&s.class_name)?;
                let oid = net.create_data_object(cid)?;
                struct_id_map.insert(s.id, oid);
                report.objects_loaded += 1;
            }
            _ => {}
        }
    }

    // -----------------------------------------------------------------
    // Pass 2B: Virtual Associations (`VR`) and Production Rules (`RULE`)
    // Remap `#id` StructId references using `struct_id_map` so round-trips stay valid!
    // -----------------------------------------------------------------
    for stmt in stmts {
        match stmt {
            Statement::Association(clause) => {
                let remapped = remap_association_struct_ids(clause, &struct_id_map);
                net.add_association_clause(remapped)?;
                report.associations_loaded += 1;
            }
            Statement::Rule(rule) => {
                let remapped = remap_rule_struct_ids(rule, &struct_id_map);
                net.add_rule(remapped)?;
                report.rules_loaded += 1;
            }
            _ => {}
        }
    }

    // -----------------------------------------------------------------
    // Pass 2C: Domain Facts (direct or via transactional rule engine)
    // -----------------------------------------------------------------
    for f in data_facts {
        let (link_id, args) = resolve_fact_args(net, f, &mut struct_id_map)?;
        if run_rules && !net.rules.is_empty() {
            net.assert_fact_tx(link_id, args)?;
        } else {
            net.assert_fact(link_id, args)?;
        }
        report.facts_loaded += 1;
    }

    Ok(report)
}

fn apply_categ_fact(net: &mut Network, f: &FactAst) -> AbrialResult<()> {
    if f.args.len() != 2 {
        return Err(AbrialError::ArityMismatch {
            relation: "CATEG".to_string(),
            expected: 2,
            actual: f.args.len(),
        });
    }
    let class_name = f.args[0].simple_ident().ok_or_else(|| AbrialError::Parse {
        line: f.span.line,
        col: f.span.col,
        message: "first argument of CATEG must be a class name".to_string(),
    })?;
    let categ_name = f.args[1].simple_ident().ok_or_else(|| AbrialError::Parse {
        line: f.span.line,
        col: f.span.col,
        message: "second argument of CATEG must be ITEM/DATA/SUPER/VALUE".to_string(),
    })?;
    let categ = Categ::from_str_name(categ_name).ok_or_else(|| {
        AbrialError::Schema(format!(
            "unknown CATEG '{categ_name}' for class '{class_name}'"
        ))
    })?;
    let cid = net.ensure_class(class_name)?;
    net.set_class_categ(cid, categ)
}

fn apply_isa_fact(net: &mut Network, f: &FactAst) -> AbrialResult<()> {
    if f.args.len() != 2 {
        return Err(AbrialError::ArityMismatch {
            relation: "ISA".to_string(),
            expected: 2,
            actual: f.args.len(),
        });
    }
    let sub_name = f.args[0].simple_ident().ok_or_else(|| AbrialError::Parse {
        line: f.span.line,
        col: f.span.col,
        message: "first argument of ISA must be a subclass name".to_string(),
    })?;
    let sup_name = f.args[1].simple_ident().ok_or_else(|| AbrialError::Parse {
        line: f.span.line,
        col: f.span.col,
        message: "second argument of ISA must be a superclass name".to_string(),
    })?;
    let sub_id = net.ensure_class(sub_name)?;
    let sup_id = net.ensure_class(sup_name)?;
    net.add_isa(sub_id, sup_id)
}

fn apply_genlk_fact(net: &mut Network, f: &FactAst) -> AbrialResult<()> {
    if f.args.len() != 2 {
        return Err(AbrialError::ArityMismatch {
            relation: "GENLK".to_string(),
            expected: 2,
            actual: f.args.len(),
        });
    }
    let class_name = f.args[0].simple_ident().ok_or_else(|| AbrialError::Parse {
        line: f.span.line,
        col: f.span.col,
        message: "first argument of GENLK must be a class name".to_string(),
    })?;
    let link_name = f.args[1].simple_ident().ok_or_else(|| AbrialError::Parse {
        line: f.span.line,
        col: f.span.col,
        message: "second argument of GENLK must be a link name".to_string(),
    })?;
    let cid = net.ensure_class(class_name)?;
    net.set_class_genlk(cid, link_name)
}

/// Resolves a parsed `FactAst` into `(link_id, Vec<ObjectId>)` according to aspect domains.
pub fn resolve_fact_args(
    net: &mut Network,
    f: &FactAst,
    struct_id_map: &mut HashMap<u64, ObjectId>,
) -> AbrialResult<(ObjectId, Vec<ObjectId>)> {
    let link_id = net.link_id(&f.rel_name).ok_or_else(|| {
        AbrialError::Schema(format!(
            "relation '{}' used in fact at {}:{} is not defined",
            f.rel_name, f.span.line, f.span.col
        ))
    })?;
    let ldef = net.links[&link_id].clone();
    if f.args.len() != ldef.arity() {
        return Err(AbrialError::ArityMismatch {
            relation: f.rel_name.clone(),
            expected: ldef.arity(),
            actual: f.args.len(),
        });
    }

    let mut resolved = Vec::with_capacity(f.args.len());
    for (term, asp) in f.args.iter().zip(ldef.aspects.iter()) {
        let oid = resolve_ground_term(net, term, asp.form.domain_class, struct_id_map)?;
        resolved.push(oid);
    }
    Ok((link_id, resolved))
}

/// Resolves a single ground `TermAst` against an expected `domain_class`.
pub fn resolve_ground_term(
    net: &mut Network,
    term: &TermAst,
    expected_domain: ObjectId,
    struct_id_map: &mut HashMap<u64, ObjectId>,
) -> AbrialResult<ObjectId> {
    match term {
        TermAst::Int(i) => {
            let nuc = net.nucleo().clone();
            if expected_domain == nuc.num {
                Ok(net.create_value_object(Value::num(*i as f64)))
            } else if net.is_subclass_of(nuc.int, expected_domain) {
                Ok(net.create_value_object(Value::Int(*i)))
            } else if net
                .class_def(expected_domain)
                .is_some_and(|c| c.categ == Categ::Item)
            {
                // Numeric entity names (e.g., Roget head `105` or date `20260101`) resolve as `ITEM`s.
                net.get_or_create_item(expected_domain, &i.to_string())
            } else {
                Ok(net.create_value_object(Value::Int(*i)))
            }
        }
        TermAst::Num(n) => Ok(net.create_value_object(Value::num(*n))),
        TermAst::Str(s) => Ok(net.create_value_object(Value::Str(s.clone()))),
        TermAst::StructId {
            id: raw,
            class_qualifier,
        } => {
            if let Some(&existing) = struct_id_map.get(raw) {
                Ok(existing)
            } else {
                let target_cls = if let Some(qname) = class_qualifier {
                    net.class_id(qname).ok_or_else(|| {
                        AbrialError::Schema(format!(
                            "unknown qualifier class '{qname}' on '#{raw}'"
                        ))
                    })?
                } else {
                    expected_domain
                };
                let oid = net.create_data_object(target_cls)?;
                struct_id_map.insert(*raw, oid);
                Ok(oid)
            }
        }
        TermAst::Ident {
            path,
            class_qualifier,
        } => {
            let target_cls = if let Some(qname) = class_qualifier {
                net.class_id(qname).ok_or_else(|| {
                    AbrialError::Schema(format!(
                        "unknown qualifier class '{qname}' on '{}'",
                        path.join("\\")
                    ))
                })?
            } else {
                expected_domain
            };
            // Check if referring to a class descriptor (e.g., `CLASS:CLASS` in `TestDB.ab`).
            if target_cls == net.nucleo().class && path.len() == 1 {
                if let Some(cid) = net.class_id(&path[0]) {
                    return Ok(cid);
                }
            }
            if target_cls == net.nucleo().link && path.len() == 1 {
                if let Some(lid) = net.link_id(&path[0]) {
                    return Ok(lid);
                }
            }
            net.resolve_or_create_path(path, target_cls)
        }
    }
}

fn remap_term_struct_id(term: &TermAst, map: &HashMap<u64, ObjectId>) -> TermAst {
    match term {
        TermAst::StructId {
            id,
            class_qualifier,
        } => TermAst::StructId {
            id: map.get(id).map(|o| o.get()).unwrap_or(*id),
            class_qualifier: class_qualifier.clone(),
        },
        other => other.clone(),
    }
}

fn remap_atom_struct_ids(
    atom: &ast::CondAtomAst,
    map: &HashMap<u64, ObjectId>,
) -> ast::CondAtomAst {
    ast::CondAtomAst {
        quantifier: atom.quantifier,
        rel_name: atom.rel_name.clone(),
        args: atom
            .args
            .iter()
            .map(|t| remap_term_struct_id(t, map))
            .collect(),
        span: atom.span,
    }
}

fn remap_association_struct_ids(
    clause: &ast::AssociationClause,
    map: &HashMap<u64, ObjectId>,
) -> ast::AssociationClause {
    ast::AssociationClause {
        rel_name: clause.rel_name.clone(),
        head_args: clause
            .head_args
            .iter()
            .map(|t| remap_term_struct_id(t, map))
            .collect(),
        body: clause
            .body
            .iter()
            .map(|a| remap_atom_struct_ids(a, map))
            .collect(),
        span: clause.span,
    }
}

fn remap_rule_struct_ids(rule: &ast::RuleAst, map: &HashMap<u64, ObjectId>) -> ast::RuleAst {
    ast::RuleAst {
        name: rule.name.clone(),
        lhs: rule
            .lhs
            .iter()
            .map(|a| remap_atom_struct_ids(a, map))
            .collect(),
        alternatives: rule
            .alternatives
            .iter()
            .map(|alt| alt.iter().map(|a| remap_atom_struct_ids(a, map)).collect())
            .collect(),
        span: rule.span,
    }
}
