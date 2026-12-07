//! Unified Knowledge Interchange Format (**UKIF v1.0**, `Innov 21` / `A-21`)
//! — zero-dependency JSON export & lossless semantic import for Abrial knowledge bases.

use crate::custom_prim::{CustomPrimitiveDef, PrimParamSpec};
use crate::ddl::serializer::export_ddl;
use crate::ddl::{load_ddl, parse_ddl};
use crate::error::{AbrialError, AbrialResult};
use crate::ids::{AspectType, Categ, LinkType, ObjectId, Value};
use crate::json::{
    fact_confidence_to_json, json_opt_str, json_str, parse_json, temporal_meta_to_json, JsonValue,
};
use crate::prob_causal::{ConfidenceFactors, FactConfidence};
use crate::provenance::FactProvenance;
use crate::schema::ClassColumnSpec;
use crate::sha256::sha256_hex;
use crate::storage::{AspectInput, Network};
use crate::temporal::TemporalMeta;
use std::collections::{BTreeMap, HashMap};

pub const UKIF_VERSION: &str = "1.0";
pub const UKIF_SCHEMA_URL: &str = "https://abrial.local/ukif/1.0";

/// Summary report returned after importing a UKIF v1.0 JSON document.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct UkifImportReport {
    pub ukif_version: String,
    pub classes_imported: usize,
    pub links_imported: usize,
    pub custom_primitives_imported: usize,
    pub objects_imported: usize,
    pub facts_imported: usize,
    pub associations_imported: usize,
    pub rules_imported: usize,
    pub tests_imported: usize,
    pub provenances_restored: usize,
    pub checksum_verified: Option<bool>,
    pub warnings: Vec<String>,
}

/// Exports all user knowledge (schema, UI metadata, objects, facts + provenance,
/// virtual associations, production rules, embedded tests, and DB custom primitives)
/// into a canonical **UKIF v1.0** JSON document with a SHA-256 content checksum.
pub fn export_ukif(net: &Network, exported_at: u64) -> String {
    let nuc = net.nucleo();
    let canonical_ddl = export_ddl(net);
    let checksum = sha256_hex(canonical_ddl.as_bytes());

    // 1. Ontology: classes
    let mut user_classes: Vec<_> = net.classes().filter(|c| !c.is_nucleo).collect();
    user_classes.sort_by_key(|c| c.id);
    let classes_json: Vec<String> = user_classes
        .iter()
        .map(|c| {
            let parents: Vec<String> = c
                .parents
                .iter()
                .filter_map(|pid| net.class_def(*pid).map(|p| json_str(&p.name)))
                .collect();
            let cols: Vec<String> = c
                .columns
                .iter()
                .map(|col| {
                    format!(
                        "{{\"link\":{},\"aspect\":{}}}",
                        json_str(&col.link_name),
                        json_str(&col.aspect_name)
                    )
                })
                .collect();
            format!(
                "{{\"name\":{},\"categ\":{},\"parents\":[{}],\"columns\":[{}],\"genlk\":{}}}",
                json_str(&c.name),
                json_str(&c.categ.to_string()),
                parents.join(","),
                cols.join(","),
                json_opt_str(c.genlk_name.as_deref()),
            )
        })
        .collect();

    // 2. Ontology: links (excluding transient events & custom primitives serialized in their own section)
    let mut user_links: Vec<_> = net
        .links()
        .filter(|l| {
            !l.is_nucleo
                && l.ltype != LinkType::Event
                && !(l.ltype == LinkType::Prim && net.custom_primitive(&l.name).is_some())
        })
        .collect();
    user_links.sort_by_key(|l| l.id);
    let links_json: Vec<String> = user_links
        .iter()
        .map(|l| {
            let aspects: Vec<String> = l
                .aspects
                .iter()
                .map(|a| {
                    let params: Vec<String> = a.param_names.iter().map(|p| json_str(p)).collect();
                    format!(
                        "{{\"name\":{},\"aspect_type\":{},\"domain\":{},\"hold\":{},\"is_ref\":{},\"is_source\":{},\"params\":[{}]}}",
                        json_str(&a.name),
                        json_str(&a.form.aspect_type.to_string()),
                        json_str(&a.form.domain_name),
                        a.form.hold,
                        a.form.is_ref,
                        a.form.is_source,
                        params.join(",")
                    )
                })
                .collect();
            let keys: Vec<String> = l
                .keys
                .iter()
                .map(|k| {
                    let names: Vec<String> = k
                        .iter()
                        .filter_map(|&idx| l.aspects.get(idx).map(|a| json_str(&a.name)))
                        .collect();
                    format!("[{}]", names.join(","))
                })
                .collect();
            format!(
                "{{\"name\":{},\"type\":{},\"aspects\":[{}],\"keys\":[{}]}}",
                json_str(&l.name),
                json_str(l.ltype.as_str()),
                aspects.join(","),
                keys.join(",")
            )
        })
        .collect();

    // 3. UI Metadata (all 8 Nucleo presentation links)
    let ui_json = export_ui_metadata_json(net);

    // 4. Objects (named + anonymous DATA objects)
    let mut user_objs: Vec<_> = net
        .objects()
        .filter(|o| !o.is_nucleo && o.value.is_none() && !nuc.is_meta_class(o.class_id))
        .collect();
    user_objs.sort_by_key(|o| o.id);
    let objs_json: Vec<String> = user_objs
        .iter()
        .map(|o| {
            let class_name = net
                .class_def(o.class_id)
                .map(|c| c.name.as_str())
                .unwrap_or("TOBJ");
            let display = net.display_object(o.id);
            let is_anon = o.name.is_none();
            format!(
                "{{\"id\":{},\"name\":{},\"display\":{},\"class\":{},\"anonymous\":{}}}",
                o.id.0,
                json_opt_str(o.name.as_deref()),
                json_str(&display),
                json_str(class_name),
                is_anon
            )
        })
        .collect();

    // 5. Facts (all user non-auto-reflexive facts, preserving named role map + optional provenance)
    let mut user_facts: Vec<_> = net
        .facts()
        .filter(|f| !f.is_nucleo && !f.is_event && !nuc.is_auto_reflexive_link(f.link_id))
        .collect();
    user_facts.sort_by_key(|f| f.id);
    let facts_json: Vec<String> = user_facts
        .iter()
        .filter_map(|f| {
            let ldef = net.link_def(f.link_id)?;
            let mut arg_items = Vec::with_capacity(f.args.len());
            let mut named_items = Vec::with_capacity(f.args.len());
            for (idx, &oid) in f.args.iter().enumerate() {
                let encoded = encode_ukif_arg(net, oid);
                if let Some(asp) = ldef.aspects.get(idx) {
                    named_items.push(format!("{}:{}", json_str(&asp.name), encoded));
                }
                arg_items.push(encoded);
            }
            let prov_json = match net.why_fact(f.id) {
                Some(p) => {
                    let steps: Vec<String> = p.steps_summary.iter().map(|s| json_str(s)).collect();
                    let rej: Vec<String> =
                        p.rejected_alternatives.iter().map(|s| json_str(s)).collect();
                    format!(
                        "{{\"root_trigger\":{},\"derived_by_rule\":{},\"steps_summary\":[{}],\"rejected_alternatives\":[{}],\"tx_hash\":{}}}",
                        json_str(&p.root_trigger),
                        json_opt_str(p.derived_by_rule.as_deref()),
                        steps.join(","),
                        rej.join(","),
                        json_str(&p.tx_hash)
                    )
                }
                None => "null".to_string(),
            };
            let temp_json = match net.fact_temporal(f.id) {
                Some(t) => temporal_meta_to_json(t),
                None => "null".to_string(),
            };
            let conf_json = match net.fact_confidence(f.id) {
                Some(c) => fact_confidence_to_json(c),
                None => "null".to_string(),
            };
            Some(format!(
                "{{\"id\":{},\"relation\":{},\"args\":[{}],\"named_args\":{{{}}},\"provenance\":{},\"temporal\":{},\"confidence\":{}}}",
                f.id.0,
                json_str(&ldef.name),
                arg_items.join(","),
                named_items.join(","),
                prov_json,
                temp_json,
                conf_json
            ))
        })
        .collect();

    // 6. Associations, Rules, Tests (reusing canonical DDL snippets for exact lossless parsing)
    let (assocs_json, rules_json, tests_json) = export_logic_sections_json(net);

    // 7. DB-stored custom primitives
    let prims_json: Vec<String> = net
        .custom_primitives()
        .map(|cp| {
            let ins: Vec<String> = cp
                .inputs
                .iter()
                .map(|p| {
                    format!(
                        "{{\"name\":{},\"domain\":{}}}",
                        json_str(&p.name),
                        json_str(&p.domain_name)
                    )
                })
                .collect();
            format!(
                "{{\"name\":{},\"inputs\":[{}],\"output\":{{\"name\":{},\"domain\":{}}},\"multi\":{},\"expr\":{},\"doc\":{},\"version\":{},\"author\":{}}}",
                json_str(&cp.name),
                ins.join(","),
                json_str(&cp.output.name),
                json_str(&cp.output.domain_name),
                cp.multi,
                json_str(&cp.expr),
                json_opt_str(cp.doc.as_deref()),
                cp.version,
                json_opt_str(cp.author.as_deref())
            )
        })
        .collect();

    format!(
        "{{\"ukif_version\":{},\"metadata\":{{\"schema_url\":{},\"source_system\":\"abrial-core-3.5\",\"exported_at\":{},\"strict_v16\":{},\"checksum_sha256\":{}}},\"ontology\":{{\"classes\":[{}],\"links\":[{}],\"ui_metadata\":{}}},\"objects\":[{}],\"facts\":[{}],\"associations\":[{}],\"rules\":[{}],\"tests\":[{}],\"custom_primitives\":[{}]}}",
        json_str(UKIF_VERSION),
        json_str(UKIF_SCHEMA_URL),
        exported_at,
        net.config().strict_v16,
        json_str(&checksum),
        classes_json.join(","),
        links_json.join(","),
        ui_json,
        objs_json.join(","),
        facts_json.join(","),
        assocs_json.join(","),
        rules_json.join(","),
        tests_json.join(","),
        prims_json.join(",")
    )
}

fn encode_ukif_arg(net: &Network, oid: ObjectId) -> String {
    if let Some(obj) = net.object(oid) {
        if let Some(val) = &obj.value {
            return match val {
                Value::Int(i) => format!("{{\"kind\":\"int\",\"value\":{i}}}"),
                Value::Num(n) => {
                    let s = if n.is_finite() {
                        let raw = format!("{n}");
                        if raw.contains('.') {
                            raw
                        } else {
                            format!("{raw}.0")
                        }
                    } else {
                        "0.0".to_string()
                    };
                    format!("{{\"kind\":\"num\",\"value\":{s}}}")
                }
                Value::Str(s) => format!("{{\"kind\":\"str\",\"value\":{}}}", json_str(s)),
            };
        }
        let class_name = net
            .class_def(obj.class_id)
            .map(|c| c.name.as_str())
            .unwrap_or("TOBJ");
        if obj.name.is_none() {
            return format!(
                "{{\"kind\":\"struct\",\"id\":{},\"class\":{}}}",
                oid.0,
                json_str(class_name)
            );
        }
        let disp = net.display_object(oid);
        return format!(
            "{{\"kind\":\"object\",\"display\":{},\"class\":{}}}",
            json_str(&disp),
            json_str(class_name)
        );
    }
    format!(
        "{{\"kind\":\"struct\",\"id\":{},\"class\":\"TOBJ\"}}",
        oid.0
    )
}

fn export_ui_metadata_json(net: &Network) -> String {
    let nuc = net.nucleo();
    let collect_slot_str = |rel_id: ObjectId| -> Vec<String> {
        let mut items = Vec::new();
        for fid in net.facts_of_link(rel_id) {
            if let Some(f) = net.fact(fid) {
                if f.args.len() == 2 {
                    if let Some(Value::Str(s)) =
                        net.object(f.args[1]).and_then(|o| o.value.as_ref())
                    {
                        items.push(format!(
                            "{{\"slot\":{},\"value\":{}}}",
                            json_str(&net.display_object(f.args[0])),
                            json_str(s)
                        ));
                    }
                }
            }
        }
        items
    };
    let collect_slot_int = |rel_id: ObjectId| -> Vec<String> {
        let mut items = Vec::new();
        for fid in net.facts_of_link(rel_id) {
            if let Some(f) = net.fact(fid) {
                if f.args.len() == 2 {
                    if let Some(Value::Int(v)) =
                        net.object(f.args[1]).and_then(|o| o.value.as_ref())
                    {
                        items.push(format!(
                            "{{\"slot\":{},\"value\":{v}}}",
                            json_str(&net.display_object(f.args[0]))
                        ));
                    }
                }
            }
        }
        items
    };
    let collect_class_slot = |rel_id: ObjectId| -> Vec<String> {
        let mut items = Vec::new();
        for fid in net.facts_of_link(rel_id) {
            if let Some(f) = net.fact(fid) {
                if f.args.len() == 2 {
                    items.push(format!(
                        "{{\"class\":{},\"slot\":{}}}",
                        json_str(&net.display_object(f.args[0])),
                        json_str(&net.display_object(f.args[1]))
                    ));
                }
            }
        }
        items
    };

    format!(
        "{{\"titles\":[{}],\"reverse_titles\":[{}],\"masks\":[{}],\"no_txt\":[{}],\"widths\":[{}],\"wide_details\":[{}],\"body_attrs\":[{}],\"root_attrs\":[{}]}}",
        collect_slot_str(nuc.rel_title).join(","),
        collect_slot_str(nuc.rel_titlr).join(","),
        collect_slot_str(nuc.rel_mask).join(","),
        collect_slot_str(nuc.rel_no_txt).join(","),
        collect_slot_int(nuc.rel_wide).join(","),
        collect_slot_int(nuc.rel_wider).join(","),
        collect_class_slot(nuc.rel_bodyatr).join(","),
        collect_class_slot(nuc.rel_rootatr).join(","),
    )
}

fn export_logic_sections_json(net: &Network) -> (Vec<String>, Vec<String>, Vec<String>) {
    // Export only logic slice via canonical serializer and split cleanly by statement type.
    let logic_ddl = crate::ddl::export_ddl_scoped(net, crate::ddl::ExportScope::Links);
    let mut assocs = Vec::new();
    let mut rules = Vec::new();
    let mut tests = Vec::new();

    for line in logic_ddl.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.contains(":-") {
            let rel = trimmed.split('(').next().unwrap_or("").trim();
            assocs.push(format!(
                "{{\"relation\":{},\"ddl\":{}}}",
                json_str(rel),
                json_str(trimmed)
            ));
        } else if let Some((name, rest)) = trimmed.split_once(":RULE(") {
            let _ = rest;
            let rdef = net.rules().find(|r| r.name == name.trim());
            let priority = rdef.map(|r| r.ast.priority).unwrap_or(0);
            let enabled = rdef.map(|r| r.ast.enabled).unwrap_or(true);
            rules.push(format!(
                "{{\"name\":{},\"priority\":{priority},\"enabled\":{enabled},\"ddl\":{}}}",
                json_str(name.trim()),
                json_str(trimmed)
            ));
        } else if let Some((name, _)) = trimmed.split_once(":TEST(") {
            tests.push(format!(
                "{{\"name\":{},\"ddl\":{}}}",
                json_str(name.trim()),
                json_str(trimmed)
            ));
        }
    }

    (assocs, rules, tests)
}

/// Imports a **UKIF v1.0** JSON document into `net`, preserving classes, ISA/CATEG,
/// links, keys, DB custom primitives, objects (including anonymous DATA structs), facts,
/// provenance records, virtual associations, production rules, and tests.
pub fn import_ukif(
    net: &mut Network,
    json_text: &str,
    run_rules: bool,
) -> AbrialResult<UkifImportReport> {
    let root = parse_json(json_text).map_err(|e| AbrialError::Parse {
        line: 1,
        col: 1,
        message: format!("invalid UKIF JSON: {e}"),
    })?;
    let version = root
        .get("ukif_version")
        .and_then(JsonValue::as_str)
        .unwrap_or("1.0")
        .to_string();
    if !version.starts_with("1.") {
        return Err(AbrialError::Schema(format!(
            "unsupported UKIF version '{version}' (expected 1.x)"
        )));
    }

    let mut report = UkifImportReport {
        ukif_version: version,
        ..Default::default()
    };

    // 1. Ontology: classes (pass 1A: definitions)
    let mut pending_categs: Vec<(String, Categ)> = Vec::new();
    let mut pending_isas: Vec<(String, String)> = Vec::new();

    if let Some(classes) = root
        .get("ontology")
        .and_then(|o| o.get("classes"))
        .and_then(JsonValue::as_array)
    {
        for cls in classes {
            let Some(name) = cls.get("name").and_then(JsonValue::as_str) else {
                continue;
            };
            let cols: Vec<ClassColumnSpec> = cls
                .get("columns")
                .and_then(JsonValue::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|c| {
                            let link_name = c.get("link").and_then(JsonValue::as_str)?.to_string();
                            let aspect_name =
                                c.get("aspect").and_then(JsonValue::as_str)?.to_string();
                            Some(ClassColumnSpec {
                                link_name,
                                aspect_name,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let genlk = cls
                .get("genlk")
                .and_then(JsonValue::as_str)
                .map(String::from);
            if net.class_id(name).is_none() {
                net.define_class(name, cols, genlk)?;
            }
            if let Some(cat_str) = cls.get("categ").and_then(JsonValue::as_str) {
                if let Some(cat) = Categ::from_str_name(cat_str) {
                    if cat != Categ::Item {
                        pending_categs.push((name.to_string(), cat));
                    }
                }
            }
            if let Some(parents) = cls.get("parents").and_then(JsonValue::as_array) {
                for p in parents {
                    if let Some(pname) = p.as_str() {
                        pending_isas.push((name.to_string(), pname.to_string()));
                    }
                }
            }
            report.classes_imported += 1;
        }
    }

    // 2. Ontology: links
    if let Some(links) = root
        .get("ontology")
        .and_then(|o| o.get("links"))
        .and_then(JsonValue::as_array)
    {
        for lk in links {
            let Some(name) = lk.get("name").and_then(JsonValue::as_str) else {
                continue;
            };
            if net.link_id(name).is_some() {
                report.links_imported += 1;
                continue;
            }
            let ltype = match lk.get("type").and_then(JsonValue::as_str).unwrap_or("REAL") {
                "VIRT" => LinkType::Virt,
                "PRIM" => LinkType::Prim,
                "EVENT" => LinkType::Event,
                _ => LinkType::Real,
            };
            let aspects_arr = lk
                .get("aspects")
                .and_then(JsonValue::as_array)
                .map(|s| s.to_vec())
                .unwrap_or_default();
            let mut aspects = Vec::with_capacity(aspects_arr.len());
            for a in &aspects_arr {
                let aname = a
                    .get("name")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("A")
                    .to_string();
                let dom_name = a
                    .get("domain")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("TOBJ");
                let dom_id = net.ensure_class(dom_name)?;
                let atype = match a
                    .get("aspect_type")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("UNIQ")
                {
                    "SET" => AspectType::Set,
                    "LIST" => AspectType::List,
                    "TARGET" => AspectType::Target,
                    _ => AspectType::Uniq,
                };
                let hold = a.get("hold").and_then(JsonValue::as_bool).unwrap_or(false);
                let is_ref = a
                    .get("is_ref")
                    .and_then(JsonValue::as_bool)
                    .unwrap_or(false);
                let is_source = a
                    .get("is_source")
                    .and_then(JsonValue::as_bool)
                    .unwrap_or(false);
                let param_names = a
                    .get("params")
                    .and_then(JsonValue::as_array)
                    .map(|ps| {
                        ps.iter()
                            .filter_map(JsonValue::as_str)
                            .map(String::from)
                            .collect()
                    })
                    .unwrap_or_default();
                aspects.push(AspectInput {
                    name: aname,
                    param_names,
                    aspect_type: atype,
                    hold,
                    is_ref,
                    is_source,
                    domain_class: dom_id,
                });
            }
            let keys: Vec<Vec<String>> = lk
                .get("keys")
                .and_then(JsonValue::as_array)
                .map(|ks| {
                    ks.iter()
                        .filter_map(JsonValue::as_array)
                        .map(|grp| {
                            grp.iter()
                                .filter_map(JsonValue::as_str)
                                .map(String::from)
                                .collect()
                        })
                        .collect()
                })
                .unwrap_or_default();
            net.define_link(name, ltype, aspects, keys)?;
            report.links_imported += 1;
        }
    }

    net.resolve_genlk_links()?;

    for (cname, categ) in pending_categs {
        if let Some(cid) = net.class_id(&cname) {
            net.set_class_categ(cid, categ)?;
        }
    }
    for (sub, sup) in pending_isas {
        let sub_id = net.ensure_class(&sub)?;
        let sup_id = net.ensure_class(&sup)?;
        net.add_isa(sub_id, sup_id)?;
    }

    // 3. DB-stored custom primitives
    if let Some(prims) = root.get("custom_primitives").and_then(JsonValue::as_array) {
        for p in prims {
            let Some(name) = p.get("name").and_then(JsonValue::as_str) else {
                continue;
            };
            let Some(expr) = p.get("expr").and_then(JsonValue::as_str) else {
                continue;
            };
            let inputs: Vec<PrimParamSpec> = p
                .get("inputs")
                .and_then(JsonValue::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| {
                            Some(PrimParamSpec {
                                name: x.get("name").and_then(JsonValue::as_str)?.to_string(),
                                domain_name: x
                                    .get("domain")
                                    .and_then(JsonValue::as_str)
                                    .unwrap_or("TOBJ")
                                    .to_string(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let output = p
                .get("output")
                .and_then(|o| {
                    Some(PrimParamSpec {
                        name: o.get("name").and_then(JsonValue::as_str)?.to_string(),
                        domain_name: o
                            .get("domain")
                            .and_then(JsonValue::as_str)
                            .unwrap_or("TOBJ")
                            .to_string(),
                    })
                })
                .unwrap_or(PrimParamSpec {
                    name: "Out".to_string(),
                    domain_name: "STR".to_string(),
                });
            let def = CustomPrimitiveDef {
                name: name.to_string(),
                inputs,
                output,
                multi: p.get("multi").and_then(JsonValue::as_bool).unwrap_or(false),
                expr: expr.to_string(),
                doc: p.get("doc").and_then(JsonValue::as_str).map(String::from),
                version: p.get("version").and_then(JsonValue::as_i64).unwrap_or(1),
                author: p
                    .get("author")
                    .and_then(JsonValue::as_str)
                    .map(String::from),
            };
            net.define_custom_primitive(def)?;
            report.custom_primitives_imported += 1;
        }
    }

    // 4. Objects (map old struct IDs to newly created DATA ObjectIds)
    let mut struct_id_map: HashMap<u64, ObjectId> = HashMap::new();
    if let Some(objs) = root.get("objects").and_then(JsonValue::as_array) {
        for o in objs {
            let class_name = o.get("class").and_then(JsonValue::as_str).unwrap_or("TOBJ");
            let cid = net.ensure_class(class_name)?;
            let is_anon = o
                .get("anonymous")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            if is_anon {
                let new_oid = net.create_data_object(cid)?;
                if let Some(old_id) = o.get("id").and_then(JsonValue::as_u64) {
                    struct_id_map.insert(old_id, new_oid);
                }
                report.objects_imported += 1;
            } else if let Some(display) = o.get("display").and_then(JsonValue::as_str) {
                let path: Vec<String> = display.split('\\').map(String::from).collect();
                let new_oid = net.resolve_or_create_path(&path, cid)?;
                if let Some(old_id) = o.get("id").and_then(JsonValue::as_u64) {
                    struct_id_map.insert(old_id, new_oid);
                }
                report.objects_imported += 1;
            }
        }
    }

    // 5. Associations, Rules, Tests (loaded before domain facts so `run_rules=true` works!)
    let mut logic_snippets = String::new();
    if let Some(assocs) = root.get("associations").and_then(JsonValue::as_array) {
        for a in assocs {
            if let Some(ddl) = a.get("ddl").and_then(JsonValue::as_str) {
                logic_snippets.push_str(ddl);
                logic_snippets.push('\n');
                report.associations_imported += 1;
            }
        }
    }
    if let Some(rules) = root.get("rules").and_then(JsonValue::as_array) {
        for r in rules {
            if let Some(ddl) = r.get("ddl").and_then(JsonValue::as_str) {
                logic_snippets.push_str(ddl);
                logic_snippets.push('\n');
                report.rules_imported += 1;
            }
        }
    }
    if let Some(tests) = root.get("tests").and_then(JsonValue::as_array) {
        for t in tests {
            if let Some(ddl) = t.get("ddl").and_then(JsonValue::as_str) {
                logic_snippets.push_str(ddl);
                logic_snippets.push('\n');
                report.tests_imported += 1;
            }
        }
    }
    if !logic_snippets.trim().is_empty() {
        let _ = parse_ddl(&logic_snippets)?;
        load_ddl(net, &logic_snippets, false)?;
    }

    // 6. Facts (+ optional provenance restoration)
    if let Some(facts) = root.get("facts").and_then(JsonValue::as_array) {
        for f in facts {
            let Some(rel_name) = f.get("relation").and_then(JsonValue::as_str) else {
                continue;
            };
            let Some(link_id) = net.link_id(rel_name) else {
                report
                    .warnings
                    .push(format!("skipped fact for unknown relation '{rel_name}'"));
                continue;
            };
            let ldef = net.links[&link_id].clone();
            let raw_args = f
                .get("args")
                .and_then(JsonValue::as_array)
                .map(|s| s.to_vec())
                .unwrap_or_default();
            if raw_args.len() != ldef.arity() {
                return Err(AbrialError::ArityMismatch {
                    relation: rel_name.to_string(),
                    expected: ldef.arity(),
                    actual: raw_args.len(),
                });
            }
            let mut resolved = Vec::with_capacity(raw_args.len());
            for (idx, arg_val) in raw_args.iter().enumerate() {
                let dom_cls = ldef.aspects[idx].form.domain_class;
                let oid = resolve_ukif_arg(net, arg_val, dom_cls, &mut struct_id_map)?;
                resolved.push(oid);
            }
            let fid_opt = if run_rules && !net.rules.is_empty() {
                let tx = net.assert_fact_tx(link_id, resolved)?;
                tx.root_fact
            } else {
                Some(net.assert_fact(link_id, resolved)?)
            };
            report.facts_imported += 1;

            if let Some(fid) = fid_opt {
                if let Some(pobj) = f.get("provenance").and_then(JsonValue::as_object) {
                    let prov = parse_ukif_provenance(fid, pobj);
                    net.set_fact_provenance(fid, prov);
                    report.provenances_restored += 1;
                }
                if let Some(tobj) = f.get("temporal").and_then(JsonValue::as_object) {
                    let tmeta = TemporalMeta {
                        valid_from: tobj.get("valid_from").and_then(JsonValue::as_i64),
                        valid_to: tobj.get("valid_to").and_then(JsonValue::as_i64),
                        created_at: tobj
                            .get("created_at")
                            .and_then(JsonValue::as_i64)
                            .unwrap_or(0),
                        ttl_seconds: tobj.get("ttl_seconds").and_then(JsonValue::as_u64),
                        on_expire_event: tobj
                            .get("on_expire_event")
                            .and_then(JsonValue::as_str)
                            .map(String::from),
                    };
                    let _ = net.set_fact_temporal(fid, tmeta);
                }
                if let Some(cobj) = f.get("confidence").and_then(JsonValue::as_object) {
                    let fobj = cobj.get("factors").and_then(JsonValue::as_object);
                    let factors = ConfidenceFactors {
                        data_quality: fobj
                            .and_then(|m| m.get("data_quality"))
                            .and_then(JsonValue::as_f64)
                            .unwrap_or(1.0),
                        rule_validity: fobj
                            .and_then(|m| m.get("rule_validity"))
                            .and_then(JsonValue::as_f64)
                            .unwrap_or(1.0),
                        model_agreement: fobj
                            .and_then(|m| m.get("model_agreement"))
                            .and_then(JsonValue::as_f64)
                            .unwrap_or(1.0),
                        data_freshness: fobj
                            .and_then(|m| m.get("data_freshness"))
                            .and_then(JsonValue::as_f64)
                            .unwrap_or(1.0),
                        semantic_coverage: fobj
                            .and_then(|m| m.get("semantic_coverage"))
                            .and_then(JsonValue::as_f64)
                            .unwrap_or(1.0),
                    };
                    let conf = FactConfidence {
                        factors,
                        source: cobj
                            .get("source")
                            .and_then(JsonValue::as_str)
                            .map(String::from),
                        approve_threshold: cobj
                            .get("approve_threshold")
                            .and_then(JsonValue::as_f64)
                            .unwrap_or(0.80),
                        decline_threshold: cobj
                            .get("decline_threshold")
                            .and_then(JsonValue::as_f64)
                            .unwrap_or(0.45),
                    };
                    let _ = net.set_fact_confidence(fid, conf);
                }
            }
        }
    }

    // Verify optional checksum against freshly exported DDL when importing into a clean DB.
    if let Some(expected_hash) = root
        .get("metadata")
        .and_then(|m| m.get("checksum_sha256"))
        .and_then(JsonValue::as_str)
    {
        let current_hash = sha256_hex(export_ddl(net).as_bytes());
        report.checksum_verified = Some(current_hash == expected_hash);
    }

    Ok(report)
}

fn resolve_ukif_arg(
    net: &mut Network,
    arg: &JsonValue,
    default_dom: ObjectId,
    struct_map: &mut HashMap<u64, ObjectId>,
) -> AbrialResult<ObjectId> {
    let kind = arg.get("kind").and_then(JsonValue::as_str).unwrap_or("str");
    match kind {
        "int" => {
            let v = arg.get("value").and_then(JsonValue::as_i64).unwrap_or(0);
            Ok(net.create_value_object(Value::Int(v)))
        }
        "num" => {
            let v = arg.get("value").and_then(JsonValue::as_f64).unwrap_or(0.0);
            Ok(net.create_value_object(Value::num(v)))
        }
        "str" => {
            let s = arg
                .get("value")
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .to_string();
            Ok(net.create_value_object(Value::Str(s)))
        }
        "struct" => {
            let old_id = arg.get("id").and_then(JsonValue::as_u64).unwrap_or(0);
            if let Some(&mapped) = struct_map.get(&old_id) {
                return Ok(mapped);
            }
            let cls_name = arg.get("class").and_then(JsonValue::as_str);
            let cid = match cls_name {
                Some(cn) => net.ensure_class(cn)?,
                None => default_dom,
            };
            let new_oid = net.create_data_object(cid)?;
            struct_map.insert(old_id, new_oid);
            Ok(new_oid)
        }
        "object" => {
            let disp = arg.get("display").and_then(JsonValue::as_str).unwrap_or("");
            let cls_name = arg.get("class").and_then(JsonValue::as_str);
            let cid = match cls_name {
                Some(cn) => net.ensure_class(cn)?,
                None => default_dom,
            };
            let path: Vec<String> = disp.split('\\').map(String::from).collect();
            if path.len() == 1 {
                if cid == net.nucleo().class {
                    return net.ensure_class(&path[0]);
                }
                if cid == net.nucleo().link {
                    if let Some(lid) = net.link_id(&path[0]) {
                        return Ok(lid);
                    }
                }
            }
            if path.len() > 1 {
                if let Some(existing) = net.resolve_local_path_in_class(&path, cid) {
                    return Ok(existing);
                }
            }
            net.resolve_or_create_path(&path, cid)
        }
        _ => {
            let s = arg
                .get("value")
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .to_string();
            Ok(net.create_value_object(Value::Str(s)))
        }
    }
}

fn parse_ukif_provenance(
    fid: crate::ids::FactId,
    obj: &BTreeMap<String, JsonValue>,
) -> FactProvenance {
    let root_trigger = obj
        .get("root_trigger")
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_string();
    let derived_by_rule = obj
        .get("derived_by_rule")
        .and_then(JsonValue::as_str)
        .map(String::from);
    let steps_summary = obj
        .get("steps_summary")
        .and_then(JsonValue::as_array)
        .map(|a| {
            a.iter()
                .filter_map(JsonValue::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    let rejected_alternatives = obj
        .get("rejected_alternatives")
        .and_then(JsonValue::as_array)
        .map(|a| {
            a.iter()
                .filter_map(JsonValue::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    let tx_hash = obj
        .get("tx_hash")
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_string();
    FactProvenance {
        fact_id: fid,
        root_trigger,
        derived_by_rule,
        steps_summary,
        rejected_alternatives,
        tx_hash,
    }
}
