use crate::error::{AbrialError, AbrialResult};
use crate::ids::{AspectType, FactId, ObjectId};
use crate::schema::ClassDef;
use crate::storage::Network;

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
}

impl Network {
    /// Lists classes in the network (`FORCLASSES` in `abrisref.htm`).
    pub fn nav_classes(&self, include_nucleo: bool) -> Vec<&ClassDef> {
        self.classes
            .values()
            .filter(|c| include_nucleo || !c.is_nucleo)
            .collect()
    }

    /// Returns all aspects applicable to `obj_id` (including inherited aspects via `ISA` up to `TOBJ`,
    /// paralleling `FORALLASP` in `abrisref.htm:2875-2877`).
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
            for asp in &ldef.aspects {
                if self.is_subclass_of(obj.class_id, asp.form.domain_class) {
                    let count = self.facts_for_slot_arg(ldef.id, asp.index, obj_id).len();
                    out.push(AspectSummary {
                        link_id: ldef.id,
                        link_name: ldef.name.clone(),
                        aspect_idx: asp.index,
                        aspect_name: asp.name.clone(),
                        aspect_type: asp.form.aspect_type,
                        count,
                    });
                }
            }
        }
        Ok(out)
    }

    /// Returns only non-empty aspects of `obj_id` (`FORNEMPASP` in `abrisref.htm`).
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

    /// Traverses all facts incident to `obj_id` along `link_name.aspect_name` (`FORASP` / `FORLINE`).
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

    /// Navigates from `obj_id` along `link_name.from_aspect` to correspondent objects in `to_aspect`
    /// (`FORALLOBJ` / `AT TO=...` in `abrisref.htm`). For binary relations, `to_aspect` may be `None`.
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
