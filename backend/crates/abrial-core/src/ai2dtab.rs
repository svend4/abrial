//! AI2DTab 2D Card-Matrix Workbench, Multi-Factor Card Scoring (`0..10`),
//! Impact Preview, and Rule-Validated Card Composition (`comparison_with_ai2dtab.md`).

use crate::error::{AbrialError, AbrialResult};
use crate::ids::{LinkType, ObjectId, Value};
use crate::storage::Network;
use std::collections::{BTreeMap, HashSet};

/// One scored semantic card inside an AI2DTab 2D matrix cell.
#[derive(Debug, Clone, PartialEq)]
pub struct MatrixCard {
    pub card_id: String,
    pub fact_id: Option<u64>,
    pub row_id: u64,
    pub col_id: u64,
    pub title: String,
    pub summary: String,
    /// Multi-factor score normalized to `[0.0, 10.0]`.
    pub score_10: f64,
    /// Calibrated confidence in `[0.0, 1.0]`.
    pub confidence: f64,
    pub linked_fact_count: usize,
    pub impacted_rules: Vec<String>,
    pub attributes: BTreeMap<String, String>,
}

/// Axis header descriptor (row or column entity) in the 2D card matrix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatrixAxisItem {
    pub object_id: u64,
    pub label: String,
    pub class_name: String,
}

/// Complete AI2DTab 2D Card-Matrix projection.
#[derive(Debug, Clone, PartialEq)]
pub struct Matrix2D {
    pub row_class: String,
    pub col_class: String,
    pub cell_link: String,
    pub rows: Vec<MatrixAxisItem>,
    pub cols: Vec<MatrixAxisItem>,
    /// Keyed by `"{row_id}:{col_id}"`.
    pub cells: BTreeMap<String, Vec<MatrixCard>>,
    pub total_cards: usize,
    pub avg_score_10: f64,
}

/// Result of `Network::combine_cards` merging two object cards with weighted scoring & rule checks.
#[derive(Debug, Clone, PartialEq)]
pub struct CombineCardsReport {
    pub target_name: String,
    pub target_object_id: u64,
    pub source_a: String,
    pub source_b: String,
    pub combined_score_10: f64,
    pub combined_confidence: f64,
    pub merged_attributes: BTreeMap<String, String>,
    pub resolved_conflicts: Vec<String>,
    pub facts_written: usize,
}

impl Network {
    /// Projects the semantic network into an AI2DTab 2D card matrix (`row_class × col_class`)
    /// connected through `cell_link` (auto-selected if omitted), scoring every card `0..10`
    /// with confidence and impacted-rule preview.
    pub fn project_2d_matrix(
        &self,
        row_class: &str,
        col_class: &str,
        cell_link: Option<&str>,
    ) -> AbrialResult<Matrix2D> {
        let row_cid = self
            .class_id(row_class)
            .ok_or_else(|| AbrialError::Schema(format!("unknown row class '{row_class}'")))?;
        let col_cid = self
            .class_id(col_class)
            .ok_or_else(|| AbrialError::Schema(format!("unknown column class '{col_class}'")))?;

        // Choose explicit or first matching user REAL link connecting row_cid and col_cid.
        let (link_id, row_slot, col_slot) = if let Some(lname) =
            cell_link.filter(|s| !s.trim().is_empty())
        {
            let lid = self
                .link_id(lname)
                .ok_or_else(|| AbrialError::Schema(format!("unknown cell link '{lname}'")))?;
            let ldef = &self.links[&lid];
            let r_idx = ldef
                .aspects
                .iter()
                .position(|a| self.is_subclass_of(row_cid, a.form.domain_class))
                .unwrap_or(0);
            let c_idx = ldef
                .aspects
                .iter()
                .enumerate()
                .position(|(i, a)| i != r_idx && self.is_subclass_of(col_cid, a.form.domain_class))
                .unwrap_or(if ldef.arity() > 1 {
                    1 - r_idx.min(1)
                } else {
                    0
                });
            (lid, r_idx, c_idx)
        } else {
            let mut found = None;
            for ldef in self.links() {
                if ldef.is_nucleo || ldef.ltype != LinkType::Real || ldef.arity() < 2 {
                    continue;
                }
                let r_idx = ldef
                    .aspects
                    .iter()
                    .position(|a| self.is_subclass_of(row_cid, a.form.domain_class));
                if let Some(ri) = r_idx {
                    let c_idx = ldef.aspects.iter().enumerate().position(|(i, a)| {
                        i != ri && self.is_subclass_of(col_cid, a.form.domain_class)
                    });
                    if let Some(ci) = c_idx {
                        found = Some((ldef.id, ri, ci));
                        break;
                    }
                }
            }
            found.ok_or_else(|| {
                AbrialError::Schema(format!(
                    "no REAL relation links '{row_class}' and '{col_class}'"
                ))
            })?
        };

        let link_name = self.links[&link_id].name.clone();
        let impacted_rules = self
            .impact_analysis(&link_name)
            .map(|imp| imp.transitive_rules)
            .unwrap_or_default();

        let mut rows: Vec<MatrixAxisItem> = self
            .objects()
            .filter(|o| !o.is_nucleo && self.is_subclass_of(o.class_id, row_cid))
            .map(|o| MatrixAxisItem {
                object_id: o.id.get(),
                label: self.display_object(o.id),
                class_name: self
                    .class_def(o.class_id)
                    .map(|c| c.name.clone())
                    .unwrap_or_default(),
            })
            .collect();
        rows.sort_by(|a, b| a.label.cmp(&b.label));

        let mut cols: Vec<MatrixAxisItem> = self
            .objects()
            .filter(|o| !o.is_nucleo && self.is_subclass_of(o.class_id, col_cid))
            .map(|o| MatrixAxisItem {
                object_id: o.id.get(),
                label: self.display_object(o.id),
                class_name: self
                    .class_def(o.class_id)
                    .map(|c| c.name.clone())
                    .unwrap_or_default(),
            })
            .collect();
        cols.sort_by(|a, b| a.label.cmp(&b.label));

        let row_set: HashSet<u64> = rows.iter().map(|r| r.object_id).collect();
        let col_set: HashSet<u64> = cols.iter().map(|c| c.object_id).collect();

        let mut cells: BTreeMap<String, Vec<MatrixCard>> = BTreeMap::new();
        let mut total_cards = 0usize;
        let mut score_sum = 0.0f64;

        let ldef = self.links[&link_id].clone();
        for fid in self.facts_of_link(link_id) {
            let Some(fact) = self.fact(fid) else {
                continue;
            };
            let Some(&r_oid) = fact.args.get(row_slot) else {
                continue;
            };
            let Some(&c_oid) = fact.args.get(col_slot) else {
                continue;
            };
            if !row_set.contains(&r_oid.get()) || !col_set.contains(&c_oid.get()) {
                continue;
            }
            let conf = self
                .evaluate_fact_confidence(fid, None)
                .map(|r| r.score)
                .unwrap_or(1.0);

            let mut attrs = BTreeMap::new();
            let mut extra_parts = Vec::new();
            let mut numeric_boost = 0.0f64;
            for (idx, &arg_oid) in fact.args.iter().enumerate() {
                let asp_name = ldef.aspects[idx].name.clone();
                let disp = if let Some(v) = self.object(arg_oid).and_then(|o| o.value.as_ref()) {
                    if let Value::Int(n) = v {
                        numeric_boost = ((*n as f64).abs().ln_1p() / 6.0).clamp(0.0, 2.0);
                    } else if let Value::Num(n) = v {
                        numeric_boost = (n.abs().ln_1p() / 6.0).clamp(0.0, 2.0);
                    }
                    format!("{v:?}")
                } else {
                    self.display_object(arg_oid)
                };
                attrs.insert(asp_name.clone(), disp.clone());
                if idx != row_slot && idx != col_slot {
                    extra_parts.push(format!("{asp_name}={disp}"));
                }
            }

            let linked_cnt = self.obj_facts.get(&r_oid).map(|v| v.len()).unwrap_or(0)
                + self.obj_facts.get(&c_oid).map(|v| v.len()).unwrap_or(0);
            let richness = ((linked_cnt as f64).ln_1p() * 0.9).clamp(0.0, 2.5);
            let score_10 = ((conf * 5.5 + richness + numeric_boost) * 100.0).round() / 100.0;
            let score_10 = score_10.clamp(0.0, 10.0);

            let title = format!(
                "{} × {}",
                self.display_object(r_oid),
                self.display_object(c_oid)
            );
            let summary = if extra_parts.is_empty() {
                format!("{link_name} (conf {:.0}%)", conf * 100.0)
            } else {
                extra_parts.join(", ")
            };

            let cell_key = format!("{}:{}", r_oid.get(), c_oid.get());
            cells.entry(cell_key).or_default().push(MatrixCard {
                card_id: format!("fact:{}", fid.get()),
                fact_id: Some(fid.get()),
                row_id: r_oid.get(),
                col_id: c_oid.get(),
                title,
                summary,
                score_10,
                confidence: (conf * 1000.0).round() / 1000.0,
                linked_fact_count: linked_cnt,
                impacted_rules: impacted_rules.clone(),
                attributes: attrs,
            });
            total_cards += 1;
            score_sum += score_10;
        }

        let avg_score_10 = if total_cards > 0 {
            ((score_sum / total_cards as f64) * 100.0).round() / 100.0
        } else {
            0.0
        };

        Ok(Matrix2D {
            row_class: row_class.to_string(),
            col_class: col_class.to_string(),
            cell_link: link_name,
            rows,
            cols,
            cells,
            total_cards,
            avg_score_10,
        })
    }

    /// Composes two cards (objects of the same or compatible class) into a new combined card
    /// named `target_name`, merging scalar attributes by confidence-weighted average for numbers
    /// and highest-confidence selection for strings, validated through active rules (`RULE`).
    pub fn combine_cards(
        &mut self,
        oid_a: ObjectId,
        oid_b: ObjectId,
        target_name: &str,
        run_rules: bool,
    ) -> AbrialResult<CombineCardsReport> {
        let Some(obj_a) = self.object(oid_a).cloned() else {
            return Err(AbrialError::Schema(format!(
                "card object #{oid_a} not found"
            )));
        };
        let Some(obj_b) = self.object(oid_b).cloned() else {
            return Err(AbrialError::Schema(format!(
                "card object #{oid_b} not found"
            )));
        };
        let name_a = self.display_object(oid_a);
        let name_b = self.display_object(oid_b);
        let target_oid = self.get_or_create_item(obj_a.class_id, target_name)?;

        let mut merged_attributes = BTreeMap::new();
        let mut resolved_conflicts = Vec::new();
        let mut facts_written = 0usize;
        let mut conf_samples = Vec::new();

        // Collect binary REAL attributes on `oid_a` and `oid_b`.
        let links: Vec<_> = self
            .links()
            .filter(|l| !l.is_nucleo && l.ltype == LinkType::Real && l.arity() == 2)
            .cloned()
            .collect();

        for ldef in links {
            if !self.is_subclass_of(obj_a.class_id, ldef.aspects[0].form.domain_class) {
                continue;
            }
            let fa = self.facts_for_slot_arg(ldef.id, 0, oid_a);
            let fb = self.facts_for_slot_arg(ldef.id, 0, oid_b);
            if fa.is_empty() && fb.is_empty() {
                continue;
            }
            let val_conf = |fids: &[crate::ids::FactId]| -> Option<(ObjectId, Option<Value>, f64)> {
                let &fid = fids.first()?;
                let f = self.fact(fid)?;
                let v_oid = f.args[1];
                let val = self.object(v_oid).and_then(|o| o.value.clone());
                let c = self
                    .evaluate_fact_confidence(fid, None)
                    .map(|r| r.score)
                    .unwrap_or(1.0);
                Some((v_oid, val, c))
            };
            let a_entry = val_conf(&fa);
            let b_entry = val_conf(&fb);

            let chosen_val_oid = match (a_entry, b_entry) {
                (Some((va_oid, Some(va), ca)), Some((_, Some(vb), cb))) => {
                    conf_samples.push((ca + cb) / 2.0);
                    match (&va, &vb) {
                        (Value::Int(x), Value::Int(y)) => {
                            let wsum = (ca + cb).max(1e-6);
                            let avg = (((*x as f64) * ca + (*y as f64) * cb) / wsum).round() as i64;
                            if x != y {
                                resolved_conflicts.push(format!(
                                    "{}: weighted merge ({x} @ {:.2} + {y} @ {:.2}) -> {avg}",
                                    ldef.name, ca, cb
                                ));
                            }
                            merged_attributes.insert(ldef.name.clone(), avg.to_string());
                            self.create_value_object(Value::Int(avg))
                        }
                        (Value::Num(x), Value::Num(y)) => {
                            let wsum = (ca + cb).max(1e-6);
                            let avg = ((x * ca + y * cb) / wsum * 100.0).round() / 100.0;
                            resolved_conflicts.push(format!(
                                "{}: weighted merge ({x} + {y}) -> {avg}",
                                ldef.name
                            ));
                            merged_attributes.insert(ldef.name.clone(), format!("{avg}"));
                            self.create_value_object(Value::num(avg))
                        }
                        _ => {
                            let (pick_val, pick_str) = if ca >= cb {
                                (va_oid, format!("{va:?}"))
                            } else {
                                let vb_oid = self.create_value_object(vb.clone());
                                (vb_oid, format!("{vb:?}"))
                            };
                            resolved_conflicts.push(format!(
                                "{}: selected higher-confidence value ({pick_str})",
                                ldef.name
                            ));
                            merged_attributes.insert(ldef.name.clone(), pick_str);
                            pick_val
                        }
                    }
                }
                (Some((va_oid, val, ca)), None) => {
                    conf_samples.push(ca);
                    let label = val
                        .map(|v| format!("{v:?}"))
                        .unwrap_or_else(|| self.display_object(va_oid));
                    merged_attributes.insert(ldef.name.clone(), label);
                    if let Some(v) = self.object(va_oid).and_then(|o| o.value.clone()) {
                        self.create_value_object(v)
                    } else {
                        va_oid
                    }
                }
                (None, Some((vb_oid, val, cb))) => {
                    conf_samples.push(cb);
                    let label = val
                        .map(|v| format!("{v:?}"))
                        .unwrap_or_else(|| self.display_object(vb_oid));
                    merged_attributes.insert(ldef.name.clone(), label);
                    if let Some(v) = self.object(vb_oid).and_then(|o| o.value.clone()) {
                        self.create_value_object(v)
                    } else {
                        vb_oid
                    }
                }
                (Some((va_oid, _, ca)), Some((vb_oid, _, cb))) => {
                    conf_samples.push((ca + cb) / 2.0);
                    let pick_oid = if ca >= cb { va_oid } else { vb_oid };
                    merged_attributes.insert(ldef.name.clone(), self.display_object(pick_oid));
                    if let Some(v) = self.object(pick_oid).and_then(|o| o.value.clone()) {
                        self.create_value_object(v)
                    } else {
                        pick_oid
                    }
                }
                (None, None) => continue,
            };

            if run_rules && !self.rules.is_empty() {
                self.assert_fact_tx(ldef.id, vec![target_oid, chosen_val_oid])?;
            } else {
                self.assert_fact(ldef.id, vec![target_oid, chosen_val_oid])?;
            }
            facts_written += 1;
        }

        let combined_confidence = if conf_samples.is_empty() {
            1.0
        } else {
            let avg = conf_samples.iter().sum::<f64>() / conf_samples.len() as f64;
            (avg * 1000.0).round() / 1000.0
        };
        let combined_score_10 =
            ((combined_confidence * 6.5 + (facts_written as f64).ln_1p() * 1.8).clamp(0.0, 10.0)
                * 100.0)
                .round()
                / 100.0;

        let _ = obj_b;
        Ok(CombineCardsReport {
            target_name: target_name.to_string(),
            target_object_id: target_oid.get(),
            source_a: name_a,
            source_b: name_b,
            combined_score_10,
            combined_confidence,
            merged_attributes,
            resolved_conflicts,
            facts_written,
        })
    }
}
