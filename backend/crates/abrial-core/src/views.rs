//! CQRS Hypertable & Auto-Generated Form projections driven by `CLASS`/`LINK` schema
//! and the 8 classic Nucleo UI metadata relations (`BODYATR`, `ROOTATR`, `TITLE`, `TITLR`,
//! `MASK`, `NO_TXT`, `WIDE`, `WIDER` — `nucleo.htm:870-910`).

use crate::error::{AbrialError, AbrialResult};
use crate::ids::{AspectType, Categ, LinkType, ObjectId, Value};
use crate::schema::LinkDef;
use crate::storage::Network;
use crate::vr::{QueryArg, QueryOptions};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Query parameters for a paginated CQRS class hypertable read model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HypertableQuery {
    pub search: Option<String>,
    pub sort_by: Option<String>,
    pub sort_desc: bool,
    pub offset: usize,
    pub limit: usize,
    pub include_subclasses: bool,
}

impl Default for HypertableQuery {
    fn default() -> Self {
        Self {
            search: None,
            sort_by: None,
            sort_desc: false,
            offset: 0,
            limit: 100,
            include_subclasses: true,
        }
    }
}

/// Column / form-field specification derived from `LINK` schema + Nucleo UI metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnViewSpec {
    pub key: String,
    pub link_name: String,
    pub link_type: String,
    pub subject_aspect: String,
    pub subject_index: usize,
    pub target_aspect: String,
    pub target_index: usize,
    pub aspect_type: String,
    pub domain_class: String,
    pub domain_categ: String,
    pub title: String,
    pub reverse_title: Option<String>,
    pub mask: Option<String>,
    pub empty_text: Option<String>,
    pub width: Option<i64>,
    pub wide_detail: Option<i64>,
    pub is_root_attr: bool,
    pub is_body_attr: bool,
    pub is_class_column: bool,
    pub editable: bool,
    pub arity: usize,
}

/// One cell value in a CQRS hypertable row or auto-generated object form.
#[derive(Debug, Clone, PartialEq)]
pub struct CellValue {
    pub fact_id: Option<u64>,
    pub object_id: Option<u64>,
    pub display: String,
    pub raw_value: Option<Value>,
    pub is_object_ref: bool,
}

/// One object row inside a CQRS class hypertable.
#[derive(Debug, Clone, PartialEq)]
pub struct HypertableRow {
    pub object_id: u64,
    pub name: String,
    pub class_name: String,
    pub value: Option<Value>,
    pub cells: BTreeMap<String, Vec<CellValue>>,
}

/// Paginated CQRS hypertable projection for a `CLASS`.
#[derive(Debug, Clone, PartialEq)]
pub struct HypertablePage {
    pub class_name: String,
    pub class_categ: String,
    pub parents: Vec<String>,
    pub subclasses: Vec<String>,
    pub columns: Vec<ColumnViewSpec>,
    pub rows: Vec<HypertableRow>,
    pub total_rows: usize,
    pub offset: usize,
    pub limit: usize,
    pub has_ui_metadata: bool,
}

/// Candidate reference target for pickers in auto-generated object forms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefCandidate {
    pub object_id: u64,
    pub label: String,
    pub class_name: String,
}

/// One form field (with current values and reference picker options).
#[derive(Debug, Clone, PartialEq)]
pub struct FormFieldSpec {
    pub section: String,
    pub column: ColumnViewSpec,
    pub values: Vec<CellValue>,
    pub candidates: Vec<RefCandidate>,
}

/// Complete declarative form specification for a single object.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectFormSpec {
    pub object_id: u64,
    pub name: String,
    pub class_name: String,
    pub class_categ: String,
    pub value: Option<Value>,
    pub root_fields: Vec<FormFieldSpec>,
    pub body_fields: Vec<FormFieldSpec>,
    pub other_fields: Vec<FormFieldSpec>,
}

/// Collected Nucleo UI metadata facts indexed by `SLOT` and `CLASS`.
#[derive(Debug, Default)]
pub(crate) struct UiMetadataIndex {
    pub titles: HashMap<ObjectId, String>,
    pub reverse_titles: HashMap<ObjectId, String>,
    pub masks: HashMap<ObjectId, String>,
    pub no_txt: HashMap<ObjectId, String>,
    pub widths: HashMap<ObjectId, i64>,
    pub wide_details: HashMap<ObjectId, i64>,
    pub body_attrs: HashMap<ObjectId, Vec<ObjectId>>,
    pub root_attrs: HashMap<ObjectId, Vec<ObjectId>>,
}

impl UiMetadataIndex {
    pub(crate) fn collect(net: &Network) -> Self {
        let mut idx = Self::default();
        let nuc = net.nucleo();

        // TITLE(slot, str)
        for fid in net.facts_of_link(nuc.rel_title) {
            if let Some(f) = net.fact(fid) {
                if f.args.len() == 2 {
                    if let Some(Value::Str(s)) =
                        net.object(f.args[1]).and_then(|o| o.value.as_ref())
                    {
                        idx.titles.insert(f.args[0], s.clone());
                    }
                }
            }
        }
        // TITLR(slot, str)
        for fid in net.facts_of_link(nuc.rel_titlr) {
            if let Some(f) = net.fact(fid) {
                if f.args.len() == 2 {
                    if let Some(Value::Str(s)) =
                        net.object(f.args[1]).and_then(|o| o.value.as_ref())
                    {
                        idx.reverse_titles.insert(f.args[0], s.clone());
                    }
                }
            }
        }
        // MASK(slot, str)
        for fid in net.facts_of_link(nuc.rel_mask) {
            if let Some(f) = net.fact(fid) {
                if f.args.len() == 2 {
                    if let Some(Value::Str(s)) =
                        net.object(f.args[1]).and_then(|o| o.value.as_ref())
                    {
                        idx.masks.insert(f.args[0], s.clone());
                    }
                }
            }
        }
        // NO_TXT(slot, str)
        for fid in net.facts_of_link(nuc.rel_no_txt) {
            if let Some(f) = net.fact(fid) {
                if f.args.len() == 2 {
                    if let Some(Value::Str(s)) =
                        net.object(f.args[1]).and_then(|o| o.value.as_ref())
                    {
                        idx.no_txt.insert(f.args[0], s.clone());
                    }
                }
            }
        }
        // WIDE(slot, int)
        for fid in net.facts_of_link(nuc.rel_wide) {
            if let Some(f) = net.fact(fid) {
                if f.args.len() == 2 {
                    if let Some(Value::Int(w)) =
                        net.object(f.args[1]).and_then(|o| o.value.as_ref())
                    {
                        idx.widths.insert(f.args[0], *w);
                    }
                }
            }
        }
        // WIDER(slot, int)
        for fid in net.facts_of_link(nuc.rel_wider) {
            if let Some(f) = net.fact(fid) {
                if f.args.len() == 2 {
                    if let Some(Value::Int(w)) =
                        net.object(f.args[1]).and_then(|o| o.value.as_ref())
                    {
                        idx.wide_details.insert(f.args[0], *w);
                    }
                }
            }
        }
        // BODYATR(class, slot)
        for fid in net.facts_of_link(nuc.rel_bodyatr) {
            if let Some(f) = net.fact(fid) {
                if f.args.len() == 2 {
                    idx.body_attrs.entry(f.args[0]).or_default().push(f.args[1]);
                }
            }
        }
        // ROOTATR(class, slot)
        for fid in net.facts_of_link(nuc.rel_rootatr) {
            if let Some(f) = net.fact(fid) {
                if f.args.len() == 2 {
                    idx.root_attrs.entry(f.args[0]).or_default().push(f.args[1]);
                }
            }
        }

        idx
    }

    fn slot_str(
        &self,
        map: &HashMap<ObjectId, String>,
        subj: ObjectId,
        targ: ObjectId,
    ) -> Option<String> {
        map.get(&subj).or_else(|| map.get(&targ)).cloned()
    }

    fn slot_i64(
        &self,
        map: &HashMap<ObjectId, i64>,
        subj: ObjectId,
        targ: ObjectId,
    ) -> Option<i64> {
        map.get(&subj).or_else(|| map.get(&targ)).copied()
    }

    fn class_has_slot(
        map: &HashMap<ObjectId, Vec<ObjectId>>,
        ancestors: &[ObjectId],
        subj: ObjectId,
        targ: ObjectId,
    ) -> bool {
        ancestors.iter().any(|cid| {
            map.get(cid)
                .map(|slots| slots.contains(&subj) || slots.contains(&targ))
                .unwrap_or(false)
        })
    }
}

fn categ_label(c: Categ) -> &'static str {
    match c {
        Categ::Item => "ITEM",
        Categ::Data => "DATA",
        Categ::Super => "SUPER",
        Categ::Value => "VALUE",
    }
}

fn aspect_type_label(a: AspectType) -> &'static str {
    match a {
        AspectType::Uniq => "UNIQ",
        AspectType::Set => "SET",
        AspectType::List => "LIST",
        AspectType::Target => "TARGET",
    }
}

fn link_type_label(lt: LinkType) -> &'static str {
    match lt {
        LinkType::Real => "REAL",
        LinkType::Virt => "VIRT",
        LinkType::Prim => "PRIM",
        LinkType::Event => "EVENT",
    }
}

impl Network {
    /// Collects all transitive `ISA` ancestors of `class_id` (including `class_id` itself).
    fn class_ancestors(&self, class_id: ObjectId) -> Vec<ObjectId> {
        let mut visited = HashSet::new();
        let mut stack = vec![class_id];
        let mut out = Vec::new();
        while let Some(cid) = stack.pop() {
            if !visited.insert(cid) {
                continue;
            }
            out.push(cid);
            if let Some(cdef) = self.class_def(cid) {
                for &p in &cdef.parents {
                    stack.push(p);
                }
            }
        }
        out
    }

    /// Collects all direct & transitive subclasses of `class_id` (excluding `class_id` itself).
    fn class_descendants(&self, class_id: ObjectId) -> Vec<ObjectId> {
        let mut out = Vec::new();
        for cdef in self.classes() {
            if cdef.id != class_id && self.is_subclass_of(cdef.id, class_id) {
                out.push(cdef.id);
            }
        }
        out.sort_by(|a, b| {
            let na = self.class_def(*a).map(|c| c.name.as_str()).unwrap_or("");
            let nb = self.class_def(*b).map(|c| c.name.as_str()).unwrap_or("");
            na.cmp(nb)
        });
        out
    }

    /// Builds ordered `ColumnViewSpec` list for `class_id` from `CLASS(...)`, relevant `LINK`s,
    /// and the 8 Nucleo UI metadata relations.
    fn build_columns_for_class(
        &self,
        class_id: ObjectId,
        ui: &UiMetadataIndex,
    ) -> (Vec<ColumnViewSpec>, bool) {
        let ancestors = self.class_ancestors(class_id);
        let ancestor_set: HashSet<ObjectId> = ancestors.iter().copied().collect();

        // Map declared CLASS(Link\Aspect, ...) order across class and ancestors.
        let mut class_col_order: HashMap<(String, String), usize> = HashMap::new();
        let mut ord_counter = 0usize;
        for &cid in &ancestors {
            if let Some(cdef) = self.class_def(cid) {
                for col in &cdef.columns {
                    class_col_order
                        .entry((col.link_name.clone(), col.aspect_name.clone()))
                        .or_insert_with(|| {
                            let idx = ord_counter;
                            ord_counter += 1;
                            idx
                        });
                }
            }
        }

        let mut seen_keys: HashSet<String> = HashSet::new();
        let mut cols: Vec<(usize, ColumnViewSpec)> = Vec::new();
        let mut has_ui_meta = false;

        let mut push_column =
            |ldef: &LinkDef, subj_idx: usize, targ_idx: usize, fallback_rank: usize| {
                let subj = &ldef.aspects[subj_idx];
                let targ = &ldef.aspects[targ_idx];
                let key = if ldef.aspects.len() == 1 {
                    format!("{}\\{}", ldef.name, subj.name)
                } else {
                    format!("{}\\{}->{}", ldef.name, subj.name, targ.name)
                };
                if !seen_keys.insert(key.clone()) {
                    return;
                }

                let title_opt = ui.slot_str(&ui.titles, subj.id, targ.id);
                let rev_title = ui.slot_str(&ui.reverse_titles, subj.id, targ.id);
                let mask = ui.slot_str(&ui.masks, subj.id, targ.id);
                let empty_text = ui.slot_str(&ui.no_txt, subj.id, targ.id);
                let width = ui.slot_i64(&ui.widths, subj.id, targ.id);
                let wide_detail = ui.slot_i64(&ui.wide_details, subj.id, targ.id);
                let is_root =
                    UiMetadataIndex::class_has_slot(&ui.root_attrs, &ancestors, subj.id, targ.id);
                let is_body =
                    UiMetadataIndex::class_has_slot(&ui.body_attrs, &ancestors, subj.id, targ.id);
                if title_opt.is_some()
                    || rev_title.is_some()
                    || mask.is_some()
                    || empty_text.is_some()
                    || width.is_some()
                    || wide_detail.is_some()
                    || is_root
                    || is_body
                {
                    has_ui_meta = true;
                }

                let is_class_col = class_col_order
                    .contains_key(&(ldef.name.clone(), subj.name.clone()))
                    || class_col_order.contains_key(&(ldef.name.clone(), targ.name.clone()));

                let default_title = if ldef.aspects.len() == 1 {
                    ldef.name.clone()
                } else if ldef.name.eq_ignore_ascii_case(&targ.name) {
                    ldef.name.clone()
                } else {
                    format!("{} ({})", ldef.name, targ.name)
                };
                let title = title_opt.unwrap_or(default_title);

                let domain_categ = self
                    .class_def(targ.form.domain_class)
                    .map(|c| categ_label(c.categ))
                    .unwrap_or("ITEM")
                    .to_string();

                let editable = ldef.ltype == LinkType::Real && ldef.aspects.len() <= 2;

                // Ordering priority bucket:
                // 0: ROOTATR, 1: BODYATR, 2: explicit CLASS(...) column, 3: REAL link, 4: VIRT link
                let bucket = if is_root {
                    0
                } else if is_body {
                    1
                } else if is_class_col {
                    2
                } else if ldef.ltype == LinkType::Real {
                    3
                } else {
                    4
                };
                let sub_order = class_col_order
                    .get(&(ldef.name.clone(), subj.name.clone()))
                    .or_else(|| class_col_order.get(&(ldef.name.clone(), targ.name.clone())))
                    .copied()
                    .unwrap_or(fallback_rank);
                let sort_rank = bucket * 100_000 + sub_order;

                cols.push((
                    sort_rank,
                    ColumnViewSpec {
                        key,
                        link_name: ldef.name.clone(),
                        link_type: link_type_label(ldef.ltype).to_string(),
                        subject_aspect: subj.name.clone(),
                        subject_index: subj_idx,
                        target_aspect: targ.name.clone(),
                        target_index: targ_idx,
                        aspect_type: aspect_type_label(subj.form.aspect_type).to_string(),
                        domain_class: targ.form.domain_name.clone(),
                        domain_categ,
                        title,
                        reverse_title: rev_title,
                        mask,
                        empty_text,
                        width,
                        wide_detail,
                        is_root_attr: is_root,
                        is_body_attr: is_body,
                        is_class_column: is_class_col,
                        editable,
                        arity: ldef.aspects.len(),
                    },
                ));
            };

        let mut links: Vec<&LinkDef> = self
            .links()
            .filter(|l| !l.is_nucleo && matches!(l.ltype, LinkType::Real | LinkType::Virt))
            .collect();
        links.sort_by(|a, b| a.name.cmp(&b.name));

        let mut seq = 0usize;
        for ldef in links {
            for (subj_idx, asp) in ldef.aspects.iter().enumerate() {
                if !ancestor_set.contains(&asp.form.domain_class) {
                    continue;
                }
                match ldef.aspects.len() {
                    1 => {
                        push_column(ldef, 0, 0, seq);
                        seq += 1;
                    }
                    2 => {
                        let targ_idx = 1 - subj_idx;
                        push_column(ldef, subj_idx, targ_idx, seq);
                        seq += 1;
                    }
                    _ => {
                        // For n-ary links (arity >= 3), expose each non-subject role as a read-only column.
                        for targ_idx in 0..ldef.aspects.len() {
                            if targ_idx != subj_idx {
                                push_column(ldef, subj_idx, targ_idx, seq);
                                seq += 1;
                            }
                        }
                    }
                }
            }
        }

        cols.sort_by(|(ra, a), (rb, b)| ra.cmp(rb).then_with(|| a.title.cmp(&b.title)));
        (cols.into_iter().map(|(_, c)| c).collect(), has_ui_meta)
    }

    /// Evaluates cell values for a single object `oid` across all `columns`.
    fn project_object_cells(
        &self,
        oid: ObjectId,
        columns: &[ColumnViewSpec],
    ) -> BTreeMap<String, Vec<CellValue>> {
        let mut cells: BTreeMap<String, Vec<CellValue>> = BTreeMap::new();

        for col in columns {
            let Some(link_id) = self.link_id(&col.link_name) else {
                continue;
            };
            let mut vals = Vec::new();
            if col.link_type == "REAL" {
                let fids = self.facts_for_slot_arg(link_id, col.subject_index, oid);
                for fid in fids {
                    let Some(fact) = self.fact(fid) else {
                        continue;
                    };
                    if col.arity == 1 {
                        vals.push(CellValue {
                            fact_id: Some(fid.get()),
                            object_id: Some(oid.get()),
                            display: "true".to_string(),
                            raw_value: Some(Value::Str("true".to_string())),
                            is_object_ref: false,
                        });
                    } else if let Some(&target_oid) = fact.args.get(col.target_index) {
                        let raw_val = self.object(target_oid).and_then(|o| o.value.clone());
                        let display = if let Some(v) = &raw_val {
                            format_value_plain(v)
                        } else {
                            self.display_object(target_oid)
                        };
                        vals.push(CellValue {
                            fact_id: Some(fid.get()),
                            object_id: Some(target_oid.get()),
                            display,
                            raw_value: raw_val.clone(),
                            is_object_ref: raw_val.is_none(),
                        });
                    }
                }
            } else if col.link_type == "VIRT" && col.arity == 2 {
                let mut qargs = vec![
                    QueryArg::Var("V".to_string()),
                    QueryArg::Var("V".to_string()),
                ];
                qargs[col.subject_index] = QueryArg::BoundObj(oid);
                qargs[col.target_index] = QueryArg::Var("V".to_string());
                let opts = QueryOptions {
                    allow_open_scan: false,
                    record_trace: false,
                    max_depth: 32,
                    max_steps: 2_000,
                };
                if let Ok(res) = self.query(&col.link_name, &qargs, opts) {
                    let mut seen_disp = HashSet::new();
                    for row in res.rows.into_iter().take(32) {
                        let target_oid = row.object_ids.get("V").copied();
                        let raw_val = row.values.get("V").cloned().or_else(|| {
                            target_oid.and_then(|id| self.object(id).and_then(|o| o.value.clone()))
                        });
                        let display = if let Some(v) = &raw_val {
                            format_value_plain(v)
                        } else if let Some(disp) = row.bindings.get("V") {
                            disp.clone()
                        } else if let Some(id) = target_oid {
                            self.display_object(id)
                        } else {
                            continue;
                        };
                        let key_pair = (target_oid.map(|x| x.get()).unwrap_or(0), display.clone());
                        if seen_disp.insert(key_pair) {
                            vals.push(CellValue {
                                fact_id: None,
                                object_id: target_oid.map(|x| x.get()),
                                display,
                                raw_value: raw_val.clone(),
                                is_object_ref: raw_val.is_none() && target_oid.is_some(),
                            });
                        }
                    }
                }
            }
            cells.insert(col.key.clone(), vals);
        }

        cells
    }

    /// Projects a CQRS paginated hypertable read model for `class_name`.
    pub fn class_hypertable(
        &self,
        class_name: &str,
        query: HypertableQuery,
    ) -> AbrialResult<HypertablePage> {
        let Some(class_id) = self.class_id(class_name) else {
            return Err(AbrialError::Schema(format!(
                "class '{class_name}' not found"
            )));
        };
        let cdef = self
            .class_def(class_id)
            .ok_or_else(|| AbrialError::Schema(format!("class '{class_name}' not found")))?;

        let ui = UiMetadataIndex::collect(self);
        let (columns, has_ui_metadata) = self.build_columns_for_class(class_id, &ui);

        let parents: Vec<String> = cdef
            .parents
            .iter()
            .filter_map(|pid| self.class_def(*pid).map(|c| c.name.clone()))
            .collect();
        let subclass_ids = self.class_descendants(class_id);
        let subclasses: Vec<String> = subclass_ids
            .iter()
            .filter_map(|sid| self.class_def(*sid).map(|c| c.name.clone()))
            .collect();

        let mut allowed_classes: HashSet<ObjectId> = HashSet::new();
        allowed_classes.insert(class_id);
        if query.include_subclasses {
            for sid in &subclass_ids {
                allowed_classes.insert(*sid);
            }
        }

        let mut rows: Vec<HypertableRow> = Vec::new();
        for obj in self.objects() {
            if obj.is_nucleo || !allowed_classes.contains(&obj.class_id) {
                continue;
            }
            let obj_class_name = self
                .class_def(obj.class_id)
                .map(|c| c.name.clone())
                .unwrap_or_default();
            let name = self.display_object(obj.id);
            let cells = self.project_object_cells(obj.id, &columns);
            rows.push(HypertableRow {
                object_id: obj.id.get(),
                name,
                class_name: obj_class_name,
                value: obj.value.clone(),
                cells,
            });
        }

        // Apply case-insensitive full-row search filter.
        if let Some(needle) = query
            .search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let needle_lc = needle.to_lowercase();
            rows.retain(|r| {
                r.name.to_lowercase().contains(&needle_lc)
                    || r.class_name.to_lowercase().contains(&needle_lc)
                    || r.cells.values().any(|vals| {
                        vals.iter()
                            .any(|v| v.display.to_lowercase().contains(&needle_lc))
                    })
            });
        }

        // Apply numeric-aware sorting.
        let sort_key = query.sort_by.as_deref().unwrap_or("name");
        rows.sort_by(|a, b| {
            let ord = match sort_key {
                "id" | "object_id" => a.object_id.cmp(&b.object_id),
                "class" | "class_name" => a
                    .class_name
                    .cmp(&b.class_name)
                    .then_with(|| a.name.cmp(&b.name)),
                "name" => compare_display(&a.name, &b.name),
                col_key => {
                    let va = a.cells.get(col_key).and_then(|v| v.first());
                    let vb = b.cells.get(col_key).and_then(|v| v.first());
                    compare_optional_cell(va, vb).then_with(|| a.name.cmp(&b.name))
                }
            };
            if query.sort_desc {
                ord.reverse()
            } else {
                ord
            }
        });

        let total_rows = rows.len();
        let limit = query.limit.clamp(1, 500);
        let offset = query.offset.min(total_rows);
        let paged_rows: Vec<HypertableRow> = rows.into_iter().skip(offset).take(limit).collect();

        Ok(HypertablePage {
            class_name: cdef.name.clone(),
            class_categ: categ_label(cdef.categ).to_string(),
            parents,
            subclasses,
            columns,
            rows: paged_rows,
            total_rows,
            offset,
            limit,
            has_ui_metadata,
        })
    }

    /// Generates an editable auto-form specification for `oid` grouped by `ROOTATR`, `BODYATR`,
    /// and remaining schema relations.
    pub fn object_form(&self, oid: ObjectId) -> AbrialResult<ObjectFormSpec> {
        let Some(obj) = self.object(oid) else {
            return Err(AbrialError::Schema(format!("object #{oid} not found")));
        };
        let Some(cdef) = self.class_def(obj.class_id) else {
            return Err(AbrialError::Schema(format!(
                "class #{} not found",
                obj.class_id
            )));
        };

        let ui = UiMetadataIndex::collect(self);
        let (columns, _) = self.build_columns_for_class(cdef.id, &ui);
        let cells = self.project_object_cells(oid, &columns);

        let mut root_fields = Vec::new();
        let mut body_fields = Vec::new();
        let mut other_fields = Vec::new();

        // Cache candidate objects per domain class name (capped at 200 per picker).
        let mut cand_cache: HashMap<String, Vec<RefCandidate>> = HashMap::new();

        for col in columns {
            let values = cells.get(&col.key).cloned().unwrap_or_default();
            let candidates = if col.editable && col.arity == 2 && col.domain_categ != "VALUE" {
                cand_cache
                    .entry(col.domain_class.clone())
                    .or_insert_with(|| self.collect_ref_candidates(&col.domain_class, 200))
                    .clone()
            } else {
                Vec::new()
            };

            let section = if col.is_root_attr {
                "root"
            } else if col.is_body_attr {
                "body"
            } else {
                "other"
            };
            let field = FormFieldSpec {
                section: section.to_string(),
                column: col,
                values,
                candidates,
            };
            match section {
                "root" => root_fields.push(field),
                "body" => body_fields.push(field),
                _ => other_fields.push(field),
            }
        }

        Ok(ObjectFormSpec {
            object_id: oid.get(),
            name: self.display_object(oid),
            class_name: cdef.name.clone(),
            class_categ: categ_label(cdef.categ).to_string(),
            value: obj.value.clone(),
            root_fields,
            body_fields,
            other_fields,
        })
    }

    fn collect_ref_candidates(
        &self,
        domain_class_name: &str,
        max_items: usize,
    ) -> Vec<RefCandidate> {
        let Some(domain_cid) = self.class_id(domain_class_name) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for obj in self.objects() {
            if obj.is_nucleo {
                continue;
            }
            if obj.class_id == domain_cid || self.is_subclass_of(obj.class_id, domain_cid) {
                let cname = self
                    .class_def(obj.class_id)
                    .map(|c| c.name.clone())
                    .unwrap_or_default();
                out.push(RefCandidate {
                    object_id: obj.id.get(),
                    label: self.display_object(obj.id),
                    class_name: cname,
                });
                if out.len() >= max_items {
                    break;
                }
            }
        }
        out.sort_by(|a, b| a.label.cmp(&b.label));
        out
    }
}

fn format_value_plain(v: &Value) -> String {
    match v {
        Value::Int(i) => i.to_string(),
        Value::Num(n) => {
            if n.fract() == 0.0 && n.abs() < 1e15 {
                format!("{n:.1}")
            } else {
                n.to_string()
            }
        }
        Value::Str(s) => s.clone(),
    }
}

fn compare_display(a: &str, b: &str) -> Ordering {
    if let (Ok(na), Ok(nb)) = (a.parse::<f64>(), b.parse::<f64>()) {
        return na.total_cmp(&nb);
    }
    a.to_lowercase().cmp(&b.to_lowercase())
}

fn compare_optional_cell(a: Option<&CellValue>, b: Option<&CellValue>) -> Ordering {
    match (a, b) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(ca), Some(cb)) => match (&ca.raw_value, &cb.raw_value) {
            (Some(Value::Int(x)), Some(Value::Int(y))) => x.cmp(y),
            (Some(Value::Int(x)), Some(Value::Num(y))) => (*x as f64).total_cmp(y),
            (Some(Value::Num(x)), Some(Value::Int(y))) => x.total_cmp(&(*y as f64)),
            (Some(Value::Num(x)), Some(Value::Num(y))) => x.total_cmp(y),
            _ => compare_display(&ca.display, &cb.display),
        },
    }
}
