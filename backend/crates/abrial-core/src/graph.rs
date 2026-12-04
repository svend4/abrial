use crate::ids::{LinkType, ObjectId};
use crate::storage::Network;
use std::collections::{BTreeMap, HashSet};

/// Graph projection mode for visualizing an Abrial semantic network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphMode {
    /// Materialized domain objects and facts (binary edges + hyperedge hubs for arity >= 3).
    Data,
    /// Reflexive schema graph: `CLASS` nodes, `ISA` inheritance edges, and `LINK` hubs to domains.
    Schema,
    /// Combined schema + data view.
    Both,
}

impl GraphMode {
    pub fn from_str_name(s: &str) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "schema" => Self::Schema,
            "both" => Self::Both,
            _ => Self::Data,
        }
    }
}

/// One node in the projected knowledge graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphNode {
    pub id: String,
    pub object_id: Option<u64>,
    /// `"object" | "class" | "link" | "hyperedge" | "value"`
    pub kind: String,
    pub label: String,
    pub class_name: String,
    pub categ: Option<String>,
    pub is_nucleo: bool,
}

/// One directed/aspect-labeled edge in the projected knowledge graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphEdge {
    pub id: String,
    pub source: String,
    pub target: String,
    pub relation: String,
    pub aspect_name: String,
    pub aspect_form: String,
    pub fact_id: Option<u64>,
}

/// Complete graph projection payload returned by `Network::to_graph`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphPayload {
    pub mode: String,
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    pub truncated: bool,
}

impl Network {
    /// Projects the semantic network into a visualizable graph preserving n-ary relations:
    /// - Binary facts (`arity == 2`) render as a direct edge between arg 0 and arg 1.
    /// - Unary facts (`arity == 1`) render as a self-loop edge on arg 0.
    /// - N-ary facts (`arity >= 3`) render via an explicit `hyperedge` hub node linked to all $n$ participants.
    pub fn to_graph(&self, mode: GraphMode, include_nucleo: bool, limit: usize) -> GraphPayload {
        let mut nodes_map: BTreeMap<String, GraphNode> = BTreeMap::new();
        let mut edges: Vec<GraphEdge> = Vec::new();
        let mut truncated = false;
        let max_nodes = limit.max(1);
        let nuc = self.nucleo();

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

        // 1. Schema view (`CLASS` nodes + `ISA` edges + `LINK` aspect edges)
        if matches!(mode, GraphMode::Schema | GraphMode::Both) {
            for cdef in self.classes() {
                if !include_nucleo && cdef.is_nucleo {
                    continue;
                }
                if nodes_map.len() >= max_nodes {
                    truncated = true;
                    break;
                }
                let nid = format!("cls:{}", cdef.id.get());
                nodes_map.insert(
                    nid.clone(),
                    GraphNode {
                        id: nid,
                        object_id: Some(cdef.id.get()),
                        kind: "class".to_string(),
                        label: cdef.name.clone(),
                        class_name: "CLASS".to_string(),
                        categ: Some(cdef.categ.as_str().to_string()),
                        is_nucleo: cdef.is_nucleo,
                    },
                );
            }

            // ISA edges between included classes
            let present_classes: HashSet<String> = nodes_map.keys().cloned().collect();
            for cdef in self.classes() {
                let src = format!("cls:{}", cdef.id.get());
                if !present_classes.contains(&src) {
                    continue;
                }
                for &parent_id in &cdef.parents {
                    let dst = format!("cls:{}", parent_id.get());
                    if !present_classes.contains(&dst) {
                        if let Some(pdef) = self.class_def(parent_id) {
                            nodes_map.entry(dst.clone()).or_insert_with(|| GraphNode {
                                id: dst.clone(),
                                object_id: Some(pdef.id.get()),
                                kind: "class".to_string(),
                                label: pdef.name.clone(),
                                class_name: "CLASS".to_string(),
                                categ: Some(pdef.categ.as_str().to_string()),
                                is_nucleo: pdef.is_nucleo,
                            });
                        }
                    }
                    edges.push(GraphEdge {
                        id: format!("isa:{}:{}", cdef.id.get(), parent_id.get()),
                        source: src.clone(),
                        target: dst,
                        relation: "ISA".to_string(),
                        aspect_name: "SUPER".to_string(),
                        aspect_form: "{&CLASS}".to_string(),
                        fact_id: None,
                    });
                }
            }

            // LINK hub nodes connecting their domain classes via aspect-labeled edges
            for ldef in self.links() {
                if (!include_nucleo && ldef.is_nucleo) || ldef.ltype == LinkType::Event {
                    continue;
                }
                if nodes_map.len() >= max_nodes {
                    truncated = true;
                    break;
                }
                let lid_key = format!("lnk:{}", ldef.id.get());
                nodes_map.insert(
                    lid_key.clone(),
                    GraphNode {
                        id: lid_key.clone(),
                        object_id: Some(ldef.id.get()),
                        kind: "link".to_string(),
                        label: format!("{} ({})", ldef.name, ldef.ltype),
                        class_name: "LINK".to_string(),
                        categ: Some(ldef.ltype.as_str().to_string()),
                        is_nucleo: ldef.is_nucleo,
                    },
                );
                for asp in &ldef.aspects {
                    let dom_key = format!("cls:{}", asp.form.domain_class.get());
                    if let Some(ddef) = self.class_def(asp.form.domain_class) {
                        nodes_map.entry(dom_key.clone()).or_insert_with(|| GraphNode {
                            id: dom_key.clone(),
                            object_id: Some(ddef.id.get()),
                            kind: "class".to_string(),
                            label: ddef.name.clone(),
                            class_name: "CLASS".to_string(),
                            categ: Some(ddef.categ.as_str().to_string()),
                            is_nucleo: ddef.is_nucleo,
                        });
                    }
                    edges.push(GraphEdge {
                        id: format!("slot:{}:{}", ldef.id.get(), asp.index),
                        source: lid_key.clone(),
                        target: dom_key,
                        relation: ldef.name.clone(),
                        aspect_name: asp.name.clone(),
                        aspect_form: asp.form.format_ddl(),
                        fact_id: None,
                    });
                }
            }
        }

        // 2. Data view (objects + facts with explicit hyperedges for arity >= 3)
        if matches!(mode, GraphMode::Data | GraphMode::Both) {
            let ensure_obj_node = |net: &Network,
                                   oid: ObjectId,
                                   map: &mut BTreeMap<String, GraphNode>|
             -> String {
                let key = format!("obj:{}", oid.get());
                map.entry(key.clone()).or_insert_with(|| {
                    let rec = net.object(oid);
                    let is_val = rec.and_then(|o| o.value.as_ref()).is_some();
                    let cls_name = rec
                        .and_then(|o| net.class_def(o.class_id))
                        .map(|c| c.name.clone())
                        .unwrap_or_else(|| "TOBJ".to_string());
                    let categ = rec
                        .and_then(|o| net.class_def(o.class_id))
                        .map(|c| c.categ.as_str().to_string());
                    GraphNode {
                        id: key.clone(),
                        object_id: Some(oid.get()),
                        kind: if is_val { "value" } else { "object" }.to_string(),
                        label: net.display_object(oid),
                        class_name: cls_name,
                        categ,
                        is_nucleo: rec.is_some_and(|o| o.is_nucleo),
                    }
                });
                key
            };

            // Add isolated named user objects first (so empty/new entities still show up).
            for obj in self.objects.values() {
                if obj.is_nucleo
                    || obj.value.is_some()
                    || obj.name.is_none()
                    || obj.class_id == nuc.class
                    || obj.class_id == nuc.link
                    || obj.class_id == nuc.slot
                    || obj.class_id == nuc.rule
                {
                    continue;
                }
                if nodes_map.len() >= max_nodes {
                    truncated = true;
                    break;
                }
                ensure_obj_node(self, obj.id, &mut nodes_map);
            }

            // Add materialized facts.
            for fact in self.facts() {
                if fact.is_event {
                    continue;
                }
                if !include_nucleo && (fact.is_nucleo || skip_reflexive.contains(&fact.link_id)) {
                    continue;
                }
                if nodes_map.len() >= max_nodes && edges.len() >= max_nodes * 2 {
                    truncated = true;
                    break;
                }
                let Some(ldef) = self.link_def(fact.link_id) else {
                    continue;
                };
                match fact.args.len() {
                    0 => {}
                    1 => {
                        let a0 = ensure_obj_node(self, fact.args[0], &mut nodes_map);
                        edges.push(GraphEdge {
                            id: format!("fact:{}", fact.id.get()),
                            source: a0.clone(),
                            target: a0,
                            relation: ldef.name.clone(),
                            aspect_name: ldef.aspects[0].name.clone(),
                            aspect_form: ldef.aspects[0].form.format_ddl(),
                            fact_id: Some(fact.id.get()),
                        });
                    }
                    2 => {
                        let a0 = ensure_obj_node(self, fact.args[0], &mut nodes_map);
                        let a1 = ensure_obj_node(self, fact.args[1], &mut nodes_map);
                        edges.push(GraphEdge {
                            id: format!("fact:{}", fact.id.get()),
                            source: a0,
                            target: a1,
                            relation: ldef.name.clone(),
                            aspect_name: format!(
                                "{} -> {}",
                                ldef.aspects[0].name, ldef.aspects[1].name
                            ),
                            aspect_form: format!(
                                "{} / {}",
                                ldef.aspects[0].form.format_ddl(),
                                ldef.aspects[1].form.format_ddl()
                            ),
                            fact_id: Some(fact.id.get()),
                        });
                    }
                    _ => {
                        // True n-ary hyperedge hub for arity >= 3!
                        let hub_id = format!("hyp:{}", fact.id.get());
                        nodes_map.insert(
                            hub_id.clone(),
                            GraphNode {
                                id: hub_id.clone(),
                                object_id: None,
                                kind: "hyperedge".to_string(),
                                label: format!("{} ({}-ary)", ldef.name, fact.args.len()),
                                class_name: ldef.name.clone(),
                                categ: Some("HYPEREDGE".to_string()),
                                is_nucleo: fact.is_nucleo,
                            },
                        );
                        for (idx, &arg_oid) in fact.args.iter().enumerate() {
                            let target = ensure_obj_node(self, arg_oid, &mut nodes_map);
                            edges.push(GraphEdge {
                                id: format!("fact:{}:{idx}", fact.id.get()),
                                source: hub_id.clone(),
                                target,
                                relation: ldef.name.clone(),
                                aspect_name: ldef.aspects[idx].name.clone(),
                                aspect_form: ldef.aspects[idx].form.format_ddl(),
                                fact_id: Some(fact.id.get()),
                            });
                        }
                    }
                }
            }
        }

        GraphPayload {
            mode: match mode {
                GraphMode::Data => "data",
                GraphMode::Schema => "schema",
                GraphMode::Both => "both",
            }
            .to_string(),
            nodes: nodes_map.into_values().collect(),
            edges,
            truncated,
        }
    }
}
