use crate::ids::{LinkType, ObjectId};
use crate::storage::Network;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

/// Graph projection mode for visualizing an Abrial semantic network.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum GraphMode {
    /// Materialized domain objects and facts (binary edges + hyperedge hubs for arity >= 3).
    #[default]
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

/// Filtering and ego-graph parameters for `Network::to_graph_filtered`.
#[derive(Debug, Clone)]
pub struct GraphQuery {
    pub mode: GraphMode,
    pub include_nucleo: bool,
    pub limit: usize,
    pub search: Option<String>,
    pub relation: Option<String>,
    pub class_filter: Option<String>,
    pub focus_object_id: Option<u64>,
    pub hops: usize,
}

impl Default for GraphQuery {
    fn default() -> Self {
        Self {
            mode: GraphMode::Data,
            include_nucleo: false,
            limit: 300,
            search: None,
            relation: None,
            class_filter: None,
            focus_object_id: None,
            hops: 1,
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

/// Complete graph projection payload returned by `Network::to_graph` / `to_graph_filtered`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphPayload {
    pub mode: String,
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    pub total_nodes: usize,
    pub total_edges: usize,
    pub focus_object_id: Option<u64>,
    pub hops: Option<usize>,
    pub truncated: bool,
}

impl Network {
    /// Projects the semantic network into a visualizable graph preserving n-ary relations.
    pub fn to_graph(&self, mode: GraphMode, include_nucleo: bool, limit: usize) -> GraphPayload {
        self.to_graph_filtered(&GraphQuery {
            mode,
            include_nucleo,
            limit,
            ..Default::default()
        })
    }

    /// Projects the semantic network with server-side search, relation/class filtering, and BFS ego-graph support.
    /// - Binary facts (`arity == 2`) render as a direct edge between arg 0 and arg 1.
    /// - Unary facts (`arity == 1`) render as a self-loop edge on arg 0.
    /// - N-ary facts (`arity >= 3`) render via an explicit `hyperedge` hub node linked to all $n$ participants.
    pub fn to_graph_filtered(&self, query: &GraphQuery) -> GraphPayload {
        let mut nodes_map: BTreeMap<String, GraphNode> = BTreeMap::new();
        let mut edges: Vec<GraphEdge> = Vec::new();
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

        // 1. Schema view (`CLASS` nodes + `ISA` edges + `LINK` hubs to domains)
        if matches!(query.mode, GraphMode::Schema | GraphMode::Both) {
            for cdef in self.classes() {
                if !query.include_nucleo && cdef.is_nucleo {
                    continue;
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

            let present_classes: HashSet<String> = nodes_map.keys().cloned().collect();
            for cdef in self.classes() {
                let src = format!("cls:{}", cdef.id.get());
                if !present_classes.contains(&src) {
                    continue;
                }
                for &parent_id in &cdef.parents {
                    let dst = format!("cls:{}", parent_id.get());
                    if !nodes_map.contains_key(&dst) {
                        if let Some(pdef) = self.class_def(parent_id) {
                            nodes_map.insert(
                                dst.clone(),
                                GraphNode {
                                    id: dst.clone(),
                                    object_id: Some(pdef.id.get()),
                                    kind: "class".to_string(),
                                    label: pdef.name.clone(),
                                    class_name: "CLASS".to_string(),
                                    categ: Some(pdef.categ.as_str().to_string()),
                                    is_nucleo: pdef.is_nucleo,
                                },
                            );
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

            for ldef in self.links() {
                if (!query.include_nucleo && ldef.is_nucleo) || ldef.ltype == LinkType::Event {
                    continue;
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
                        nodes_map
                            .entry(dom_key.clone())
                            .or_insert_with(|| GraphNode {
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
        if matches!(query.mode, GraphMode::Data | GraphMode::Both) {
            let ensure_obj_node =
                |net: &Network, oid: ObjectId, map: &mut BTreeMap<String, GraphNode>| -> String {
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
                ensure_obj_node(self, obj.id, &mut nodes_map);
            }

            for fact in self.facts() {
                if fact.is_event {
                    continue;
                }
                if !query.include_nucleo
                    && (fact.is_nucleo || skip_reflexive.contains(&fact.link_id))
                {
                    continue;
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

        let total_nodes = nodes_map.len();
        let total_edges = edges.len();

        // 3. Relation filter
        if let Some(rel) = query
            .relation
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            edges.retain(|e| e.relation.eq_ignore_ascii_case(rel));
            let incident: HashSet<String> = edges
                .iter()
                .flat_map(|e| [e.source.clone(), e.target.clone()])
                .collect();
            nodes_map.retain(|id, _| incident.contains(id));
        }

        // 4. Class filter
        if let Some(cls) = query
            .class_filter
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let matched: HashSet<String> = nodes_map
                .values()
                .filter(|n| {
                    n.class_name.eq_ignore_ascii_case(cls)
                        || (n.kind == "class" && n.label.eq_ignore_ascii_case(cls))
                })
                .map(|n| n.id.clone())
                .collect();
            let mut keep = matched.clone();
            // Include hyperedge hubs that connect at least one matched node.
            for e in &edges {
                if matched.contains(&e.target)
                    && nodes_map
                        .get(&e.source)
                        .is_some_and(|n| n.kind == "hyperedge")
                {
                    keep.insert(e.source.clone());
                }
            }
            nodes_map.retain(|id, _| keep.contains(id));
            edges.retain(|e| keep.contains(&e.source) && keep.contains(&e.target));
        }

        // 5. BFS Ego-Graph around `focus_object_id` (1..=3 logical hops, stepping smoothly across hyperedge hubs)
        let mut priority_ids: HashSet<String> = HashSet::new();
        let active_hops = if let Some(focus_oid) = query.focus_object_id {
            let max_hops = query.hops.clamp(1, 3);
            let seeds: Vec<String> = nodes_map
                .values()
                .filter(|n| n.object_id == Some(focus_oid))
                .map(|n| n.id.clone())
                .collect();
            for s in &seeds {
                priority_ids.insert(s.clone());
            }
            if !seeds.is_empty() {
                let adj = build_undirected_adj(&edges);
                let visited = bfs_ego(&nodes_map, &adj, &seeds, max_hops);
                nodes_map.retain(|id, _| visited.contains(id));
                edges.retain(|e| visited.contains(&e.source) && visited.contains(&e.target));
            } else {
                nodes_map.clear();
                edges.clear();
            }
            Some(max_hops)
        } else {
            None
        };

        // 6. Search filter (matched nodes + immediate 1-hop neighborhood for context)
        if let Some(needle_raw) = query
            .search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let needle = needle_raw.to_lowercase();
            let matched: Vec<String> = nodes_map
                .values()
                .filter(|n| {
                    n.label.to_lowercase().contains(&needle)
                        || n.class_name.to_lowercase().contains(&needle)
                })
                .map(|n| n.id.clone())
                .collect();
            for m in &matched {
                priority_ids.insert(m.clone());
            }
            if matched.is_empty() {
                nodes_map.clear();
                edges.clear();
            } else {
                let adj = build_undirected_adj(&edges);
                let keep = bfs_ego(&nodes_map, &adj, &matched, 1);
                nodes_map.retain(|id, _| keep.contains(id));
                edges.retain(|e| keep.contains(&e.source) && keep.contains(&e.target));
            }
        }

        // 7. Apply node limit (retaining focus/search priority nodes first)
        let max_nodes = query.limit.max(1);
        let truncated = nodes_map.len() > max_nodes;
        let nodes: Vec<GraphNode> = if truncated {
            let mut prioritized = Vec::with_capacity(max_nodes);
            let mut rest = Vec::new();
            for node in nodes_map.into_values() {
                if priority_ids.contains(&node.id) {
                    prioritized.push(node);
                } else {
                    rest.push(node);
                }
            }
            prioritized.extend(rest);
            prioritized.truncate(max_nodes);
            let kept: HashSet<String> = prioritized.iter().map(|n| n.id.clone()).collect();
            edges.retain(|e| kept.contains(&e.source) && kept.contains(&e.target));
            prioritized
        } else {
            nodes_map.into_values().collect()
        };

        GraphPayload {
            mode: match query.mode {
                GraphMode::Data => "data",
                GraphMode::Schema => "schema",
                GraphMode::Both => "both",
            }
            .to_string(),
            nodes,
            edges,
            total_nodes,
            total_edges,
            focus_object_id: query.focus_object_id,
            hops: active_hops,
            truncated,
        }
    }
}

fn build_undirected_adj(edges: &[GraphEdge]) -> HashMap<String, Vec<String>> {
    let mut adj: HashMap<String, Vec<String>> = HashMap::new();
    for e in edges {
        adj.entry(e.source.clone())
            .or_default()
            .push(e.target.clone());
        adj.entry(e.target.clone())
            .or_default()
            .push(e.source.clone());
    }
    adj
}

/// 0-1 BFS where stepping *into* a `hyperedge` or `link` hub costs 0 extra hop, so traversing
/// `EntityA -> hyperedge -> EntityB` counts as 1 logical hop.
fn bfs_ego(
    nodes_map: &BTreeMap<String, GraphNode>,
    adj: &HashMap<String, Vec<String>>,
    seeds: &[String],
    max_hops: usize,
) -> HashSet<String> {
    let mut dist: HashMap<String, usize> = HashMap::new();
    let mut queue: VecDeque<String> = VecDeque::new();
    for s in seeds {
        dist.insert(s.clone(), 0);
        queue.push_back(s.clone());
    }

    while let Some(curr) = queue.pop_front() {
        let d = dist[&curr];
        let Some(neighbors) = adj.get(&curr) else {
            continue;
        };
        for nb in neighbors {
            let is_hub = nodes_map
                .get(nb)
                .is_some_and(|n| n.kind == "hyperedge" || n.kind == "link");
            let step_cost = if is_hub { 0 } else { 1 };
            let next_d = d + step_cost;
            if next_d > max_hops {
                continue;
            }
            if dist.get(nb).is_none_or(|&prev| next_d < prev) {
                dist.insert(nb.clone(), next_d);
                if step_cost == 0 {
                    queue.push_front(nb.clone());
                } else {
                    queue.push_back(nb.clone());
                }
            }
        }
    }
    dist.into_keys().collect()
}
