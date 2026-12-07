use crate::error::{AbrialError, AbrialResult};
use crate::ids::{AspectType, FactId, LinkType, ObjectId};
use crate::schema::ClassDef;
use crate::storage::Network;
use crate::vr::{QueryArg, QueryOptions, QueryResult};

/// Cursor selector paralleling Abris `AT NEAR=FIRST|LAST|offset` (`abrisref.htm:991-1116`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorPosition {
    First,
    Last,
    Index(usize),
}

/// Summary of one aspect applicable to an object (`FORALLASP` / `FORNEMPASP`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AspectSummary {
    pub link_id: ObjectId,
    pub link_name: String,
    pub aspect_idx: usize,
    pub aspect_name: String,
    pub aspect_type: AspectType,
    pub count: usize,
    pub is_virtual: bool,
}

/// One argument inside a computed virtual aspect tuple (`vr.htm:641-666`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavVirtualArg {
    pub aspect: String,
    pub object_id: Option<ObjectId>,
    pub display: String,
    pub class_name: String,
}

/// One computed virtual tuple navigated from an object along a `LinkType::Virt` aspect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavVirtualTuple {
    pub link_id: ObjectId,
    pub relation: String,
    pub args: Vec<NavVirtualArg>,
}

impl Network {
    /// Safely evaluates a `LinkType::Virt` relation with `obj_id` bound at `asp_idx` if
    /// no other aspect requires an additional `*` source input (`abrisman.htm:3275-3281`).
    fn nav_eval_virt_link(
        &self,
        link_id: ObjectId,
        asp_idx: usize,
        obj_id: ObjectId,
    ) -> Option<QueryResult> {
        let ldef = self.links.get(&link_id)?;
        if ldef.ltype != LinkType::Virt {
            return None;
        }
        let asp = ldef.aspects.get(asp_idx)?;
        if asp.form.aspect_type == AspectType::Target {
            return None;
        }
        // If another aspect is marked `*` (required source), single-object navigation cannot bind it.
        if ldef
            .aspects
            .iter()
            .enumerate()
            .any(|(i, a)| i != asp_idx && a.form.is_source)
        {
            return None;
        }
        let args: Vec<QueryArg> = (0..ldef.arity())
            .map(|i| {
                if i == asp_idx {
                    QueryArg::BoundObj(obj_id)
                } else {
                    QueryArg::Var(format!("_nav_{i}"))
                }
            })
            .collect();
        self.query(
            &ldef.name,
            &args,
            QueryOptions {
                allow_open_scan: false,
                record_trace: false,
                max_depth: 32,
                max_steps: 10_000,
            },
        )
        .ok()
    }

    /// Lists classes in the network (`FORCLASSES` in `abrisref.htm`).
    pub fn nav_classes(&self, include_nucleo: bool) -> Vec<&ClassDef> {
        self.classes
            .values()
            .filter(|c| include_nucleo || !c.is_nucleo)
            .collect()
    }

    /// Returns all aspects applicable to `obj_id` (including inherited aspects via `ISA` up to `TOBJ`,
    /// and transparently evaluating computable `LinkType::Virt` aspects per `abrisman.htm:3275-3281`).
    pub fn nav_all_aspects(
        &self,
        obj_id: ObjectId,
        include_nucleo: bool,
    ) -> AbrialResult<Vec<AspectSummary>> {
        let obj = self
            .object(obj_id)
            .ok_or_else(|| AbrialError::Query(format!("unknown object {obj_id}")))?;
        let mut out = Vec::new();
        for ldef in self.links.values() {
            if !include_nucleo && ldef.is_nucleo {
                continue;
            }
            if ldef.ltype == LinkType::Event {
                continue;
            }
            let is_virtual = ldef.ltype == LinkType::Virt;
            for asp in &ldef.aspects {
                if self.is_subclass_of(obj.class_id, asp.form.domain_class) {
                    let count = if is_virtual {
                        self.nav_eval_virt_link(ldef.id, asp.index, obj_id)
                            .map(|qr| qr.rows.len())
                            .unwrap_or(0)
                    } else {
                        self.facts_for_slot_arg(ldef.id, asp.index, obj_id).len()
                    };
                    out.push(AspectSummary {
                        link_id: ldef.id,
                        link_name: ldef.name.clone(),
                        aspect_idx: asp.index,
                        aspect_name: asp.name.clone(),
                        aspect_type: asp.form.aspect_type,
                        count,
                        is_virtual,
                    });
                }
            }
        }
        Ok(out)
    }

    /// Returns only non-empty aspects of `obj_id` (`FORNEMPASP` in `abrisref.htm`),
    /// transparently including computable virtual associations.
    pub fn nav_non_empty_aspects(
        &self,
        obj_id: ObjectId,
        include_nucleo: bool,
    ) -> AbrialResult<Vec<AspectSummary>> {
        Ok(self
            .nav_all_aspects(obj_id, include_nucleo)?
            .into_iter()
            .filter(|a| a.count > 0)
            .collect())
    }

    /// Traverses all materialized facts incident to `obj_id` along `link_name.aspect_name` (`FORASP` / `FORLINE`).
    pub fn nav_aspect_facts(
        &self,
        obj_id: ObjectId,
        link_name: &str,
        aspect_name: &str,
    ) -> AbrialResult<Vec<FactId>> {
        let link_id = self
            .link_id(link_name)
            .ok_or_else(|| AbrialError::Query(format!("unknown relation '{link_name}'")))?;
        let ldef = &self.links[&link_id];
        let asp_idx = ldef.aspect_index(aspect_name).ok_or_else(|| {
            AbrialError::Query(format!(
                "unknown aspect '{aspect_name}' on relation '{link_name}'"
            ))
        })?;
        Ok(self.facts_for_slot_arg(link_id, asp_idx, obj_id))
    }

    /// Single-pass object aspect inspection returning summaries together with their materialized
    /// `FactId`s or computed `NavVirtualTuple`s (evaluating each `VIRT` association at most once).
    pub fn nav_aspects_with_rows(
        &self,
        obj_id: ObjectId,
        include_nucleo: bool,
        include_empty: bool,
    ) -> AbrialResult<Vec<(AspectSummary, Vec<FactId>, Vec<NavVirtualTuple>)>> {
        let obj = self
            .object(obj_id)
            .ok_or_else(|| AbrialError::Query(format!("unknown object {obj_id}")))?;
        let mut out = Vec::new();
        for ldef in self.links.values() {
            if !include_nucleo && ldef.is_nucleo {
                continue;
            }
            if ldef.ltype == LinkType::Event {
                continue;
            }
            let is_virtual = ldef.ltype == LinkType::Virt;
            for asp in &ldef.aspects {
                if !self.is_subclass_of(obj.class_id, asp.form.domain_class) {
                    continue;
                }
                let (facts, virt_rows, count) = if is_virtual {
                    let rows = match self.nav_eval_virt_link(ldef.id, asp.index, obj_id) {
                        Some(qr) => self.build_virtual_tuples(ldef, asp.index, obj_id, qr),
                        None => Vec::new(),
                    };
                    let c = rows.len();
                    (Vec::new(), rows, c)
                } else {
                    let fids = self.facts_for_slot_arg(ldef.id, asp.index, obj_id);
                    let c = fids.len();
                    (fids, Vec::new(), c)
                };
                if !include_empty && count == 0 {
                    continue;
                }
                out.push((
                    AspectSummary {
                        link_id: ldef.id,
                        link_name: ldef.name.clone(),
                        aspect_idx: asp.index,
                        aspect_name: asp.name.clone(),
                        aspect_type: asp.form.aspect_type,
                        count,
                        is_virtual,
                    },
                    facts,
                    virt_rows,
                ));
            }
        }
        Ok(out)
    }

    fn build_virtual_tuples(
        &self,
        ldef: &crate::schema::LinkDef,
        asp_idx: usize,
        obj_id: ObjectId,
        qr: QueryResult,
    ) -> Vec<NavVirtualTuple> {
        let self_class = self
            .object(obj_id)
            .and_then(|o| self.class_def(o.class_id))
            .map(|c| c.name.clone())
            .unwrap_or_else(|| "TOBJ".to_string());
        let self_display = self.display_object(obj_id);

        let mut out = Vec::with_capacity(qr.rows.len());
        for row in qr.rows {
            let mut args = Vec::with_capacity(ldef.arity());
            for (i, asp) in ldef.aspects.iter().enumerate() {
                if i == asp_idx {
                    args.push(NavVirtualArg {
                        aspect: asp.name.clone(),
                        object_id: Some(obj_id),
                        display: self_display.clone(),
                        class_name: self_class.clone(),
                    });
                } else {
                    let var = format!("_nav_{i}");
                    let oid = row.object_ids.get(&var).copied();
                    let display = row
                        .bindings
                        .get(&var)
                        .cloned()
                        .unwrap_or_else(|| "?".to_string());
                    let class_name = oid
                        .and_then(|id| self.object(id))
                        .and_then(|o| self.class_def(o.class_id))
                        .map(|c| c.name.clone())
                        .unwrap_or_else(|| asp.form.domain_name.clone());
                    args.push(NavVirtualArg {
                        aspect: asp.name.clone(),
                        object_id: oid,
                        display,
                        class_name,
                    });
                }
            }
            out.push(NavVirtualTuple {
                link_id: ldef.id,
                relation: ldef.name.clone(),
                args,
            });
        }
        out
    }

    /// Evaluates virtual tuples incident to `obj_id` along a `LinkType::Virt` aspect (`vr.htm:641-666`).
    pub fn nav_aspect_virtual_rows(
        &self,
        obj_id: ObjectId,
        link_name: &str,
        aspect_name: &str,
    ) -> AbrialResult<Vec<NavVirtualTuple>> {
        let link_id = self
            .link_id(link_name)
            .ok_or_else(|| AbrialError::Query(format!("unknown relation '{link_name}'")))?;
        let ldef = &self.links[&link_id];
        let asp_idx = ldef.aspect_index(aspect_name).ok_or_else(|| {
            AbrialError::Query(format!(
                "unknown aspect '{aspect_name}' on relation '{link_name}'"
            ))
        })?;
        let Some(qr) = self.nav_eval_virt_link(link_id, asp_idx, obj_id) else {
            return Ok(Vec::new());
        };
        Ok(self.build_virtual_tuples(ldef, asp_idx, obj_id, qr))
    }

    /// Navigates from `obj_id` along `link_name.from_aspect` to correspondent objects in `to_aspect`
    /// (`FORALLOBJ` / `AT TO=...` in `abrisref.htm`), transparently supporting `LinkType::Virt`.
    pub fn nav_aspect_targets(
        &self,
        obj_id: ObjectId,
        link_name: &str,
        from_aspect: &str,
        to_aspect: Option<&str>,
    ) -> AbrialResult<Vec<ObjectId>> {
        let link_id = self
            .link_id(link_name)
            .ok_or_else(|| AbrialError::Query(format!("unknown relation '{link_name}'")))?;
        let ldef = &self.links[&link_id];
        let from_idx = ldef.aspect_index(from_aspect).ok_or_else(|| {
            AbrialError::Query(format!(
                "unknown aspect '{from_aspect}' on relation '{link_name}'"
            ))
        })?;
        let to_idx = match to_aspect {
            Some(tname) => ldef.aspect_index(tname).ok_or_else(|| {
                AbrialError::Query(format!(
                    "unknown target aspect '{tname}' on relation '{link_name}'"
                ))
            })?,
            None => {
                if ldef.arity() != 2 {
                    return Err(AbrialError::Query(format!(
                        "relation '{link_name}' has arity {}; explicit `to_aspect` is required",
                        ldef.arity()
                    )));
                }
                1 - from_idx
            }
        };

        if ldef.ltype == LinkType::Virt {
            let Some(qr) = self.nav_eval_virt_link(link_id, from_idx, obj_id) else {
                return Ok(Vec::new());
            };
            if to_idx == from_idx {
                return Ok(vec![obj_id; qr.rows.len()]);
            }
            let key = format!("_nav_{to_idx}");
            return Ok(qr
                .rows
                .into_iter()
                .filter_map(|r| r.object_ids.get(&key).copied())
                .collect());
        }

        let fids = self.facts_for_slot_arg(link_id, from_idx, obj_id);
        Ok(fids
            .into_iter()
            .filter_map(|fid| self.fact(fid).map(|f| f.args[to_idx]))
            .collect())
    }

    /// Selects a single correspondent object by cursor position (`AT NEAR=FIRST|LAST|offset`).
    pub fn nav_at(
        &self,
        obj_id: ObjectId,
        link_name: &str,
        from_aspect: &str,
        to_aspect: Option<&str>,
        pos: CursorPosition,
    ) -> AbrialResult<Option<ObjectId>> {
        let targets = self.nav_aspect_targets(obj_id, link_name, from_aspect, to_aspect)?;
        Ok(match pos {
            CursorPosition::First => targets.first().copied(),
            CursorPosition::Last => targets.last().copied(),
            CursorPosition::Index(i) => targets.get(i).copied(),
        })
    }
}
