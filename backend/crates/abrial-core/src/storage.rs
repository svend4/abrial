use crate::custom_prim::{validate_custom_primitive, CustomPrimitiveDef};
use crate::ddl::ast::{AssociationClause, CondAtomAst, Quantifier, RuleAst, TermAst, TestCaseAst};
use crate::ddl::{normalize_cond_atom, reorder_named_args};
use crate::dialog4::Dialog4State;
use crate::error::{AbrialError, AbrialResult};
use crate::ids::{AspectType, Categ, FactId, LinkType, NucleoConfig, ObjectId, Value};
use crate::neuro::EmbeddingRecord;
use crate::nucleo::{bootstrap_nucleo, NucleoIds};
use crate::primitives::{values_equal, PrimitiveOp};
use crate::prob_causal::FactConfidence;
use crate::provenance::FactProvenance;
use crate::schema::{
    AspectDef, AspectForm, AssociationDef, ClassColumnSpec, ClassDef, FactRecord, LinkDef,
    ObjectRecord, RuleDef,
};
use crate::temporal::TemporalMeta;
use crate::trust::TrustStore;
use crate::tx::{Savepoint, UndoEntry, UndoLog};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

/// Pilot Stage 0: refuses `ACTOR(V)` where `V` is a plain variable used nowhere else in the rule.
/// Such a variable binds to whoever is calling, so `ACTOR(owner)` would silently match any caller;
/// a fixed name must be written as a string (`ACTOR("owner")`).
fn check_actor_singletons(ast: &RuleAst) -> AbrialResult<()> {
    let atoms = || {
        ast.lhs
            .iter()
            .chain(ast.require.iter())
            .chain(ast.ensure.iter())
            .chain(ast.alternatives.iter().flatten())
    };
    for atom in atoms() {
        if atom.rel_name != "ACTOR" || atom.args.len() != 1 {
            continue;
        }
        let Some(var) = atom.args[0].simple_ident() else {
            continue;
        };
        if var == "_" {
            continue;
        }
        let uses = atoms()
            .flat_map(|a| a.args.iter())
            .filter(|t| t.simple_ident() == Some(var))
            .count();
        if uses < 2 {
            return Err(AbrialError::Schema(format!(
                "rule '{}': ACTOR({var}) uses '{var}' only once, so it matches any authenticated caller; write ACTOR(\"{var}\") to require that name, or reuse the variable (e.g. NE({var}, R))",
                ast.name
            )));
        }
    }
    Ok(())
}

/// Typed comparison atom for deterministic `SET` aspect ordering (`ddl.htm:478-481`),
/// ensuring numeric values sort numerically (`-5 < 2 < 2.5 < 10`) rather than lexicographically.
#[derive(Debug, Clone)]
enum SortKeyAtom {
    Int(i64),
    Num(f64),
    Text(String),
}

impl SortKeyAtom {
    fn canonical_f64(v: f64) -> f64 {
        if v == 0.0 {
            0.0
        } else {
            v
        }
    }
}

impl PartialEq for SortKeyAtom {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for SortKeyAtom {}

impl PartialOrd for SortKeyAtom {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for SortKeyAtom {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (SortKeyAtom::Int(a), SortKeyAtom::Int(b)) => a.cmp(b),
            (SortKeyAtom::Int(a), SortKeyAtom::Num(b)) => {
                Self::canonical_f64(*a as f64).total_cmp(&Self::canonical_f64(*b))
            }
            (SortKeyAtom::Num(a), SortKeyAtom::Int(b)) => {
                Self::canonical_f64(*a).total_cmp(&Self::canonical_f64(*b as f64))
            }
            (SortKeyAtom::Num(a), SortKeyAtom::Num(b)) => {
                Self::canonical_f64(*a).total_cmp(&Self::canonical_f64(*b))
            }
            (SortKeyAtom::Int(_) | SortKeyAtom::Num(_), SortKeyAtom::Text(_)) => Ordering::Less,
            (SortKeyAtom::Text(_), SortKeyAtom::Int(_) | SortKeyAtom::Num(_)) => Ordering::Greater,
            (SortKeyAtom::Text(a), SortKeyAtom::Text(b)) => a.cmp(b),
        }
    }
}

/// Input specification for defining one aspect of a `LINK`.
#[derive(Debug, Clone)]
pub struct AspectInput {
    pub name: String,
    pub param_names: Vec<String>,
    pub aspect_type: AspectType,
    pub hold: bool,
    pub is_ref: bool,
    pub is_source: bool,
    pub domain_class: ObjectId,
}

/// Summary statistics of the semantic network (distinguishing Nucleo vs user elements).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkStats {
    pub total_classes: usize,
    pub user_classes: usize,
    pub total_links: usize,
    pub user_links: usize,
    pub total_objects: usize,
    pub user_objects: usize,
    pub total_facts: usize,
    pub user_facts: usize,
    pub associations: usize,
    pub rules: usize,
}

/// Core semantic active database implementing the Abrial object-aspect network.
#[derive(Debug, Clone)]
pub struct Network {
    pub(crate) config: NucleoConfig,
    pub(crate) nucleo: Option<NucleoIds>,
    next_obj_id: u64,
    next_fact_id: u64,

    pub(crate) objects: BTreeMap<ObjectId, ObjectRecord>,
    pub(crate) classes: BTreeMap<ObjectId, ClassDef>,
    pub(crate) class_by_name: BTreeMap<String, ObjectId>,
    pub(crate) links: BTreeMap<ObjectId, LinkDef>,
    pub(crate) link_by_name: BTreeMap<String, ObjectId>,

    /// Global class dictionaries: `(class_id, name) -> ObjectId`.
    pub(crate) global_dict: BTreeMap<(ObjectId, String), ObjectId>,
    /// Local `GENLK` dictionaries: `(parent_obj, class_id, local_name) -> ObjectId`.
    pub(crate) local_dict: BTreeMap<(ObjectId, ObjectId, String), ObjectId>,

    pub(crate) facts: BTreeMap<FactId, FactRecord>,
    pub(crate) facts_by_link: BTreeMap<ObjectId, Vec<FactId>>,
    /// Symmetric inverted index: `(link_id, aspect_idx, obj_id) -> Vec<FactId>`.
    pub(crate) aspect_obj_index: HashMap<(ObjectId, usize, ObjectId), Vec<FactId>>,
    /// Symmetric value index for scalar `Value` objects: `(link_id, aspect_idx, Value) -> Vec<FactId>`.
    pub(crate) aspect_val_index: HashMap<(ObjectId, usize, Value), Vec<FactId>>,
    /// Reverse adjacency: `obj_id -> Vec<(FactId, aspect_idx)>`.
    pub(crate) obj_facts: HashMap<ObjectId, Vec<(FactId, usize)>>,

    /// Virtual relation definitions keyed by `link_id`.
    pub(crate) associations: BTreeMap<ObjectId, AssociationDef>,
    /// Production rule definitions keyed by rule descriptor `ObjectId`.
    pub(crate) rules: BTreeMap<ObjectId, RuleDef>,
    /// Predicate trigger index for positive LHS atoms: `link_id -> Vec<rule_id>`.
    pub(crate) rules_by_predicate: HashMap<ObjectId, Vec<ObjectId>>,
    /// Predicate trigger index for negated LHS atoms (`~Rel(...)`), activated on fact retraction.
    pub(crate) neg_rules_by_predicate: HashMap<ObjectId, Vec<ObjectId>>,
    /// Rule lookup by name.
    pub(crate) rule_by_name: BTreeMap<String, ObjectId>,

    /// Materialized reflexive `KEY_` descriptor objects owned by each user `LINK`.
    pub(crate) link_key_objects: HashMap<ObjectId, Vec<ObjectId>>,
    /// Materialized reflexive AST objects (`ALT`, `COND`, `VARI`, `REF`, `LITER`, values) owned by each VR `LINK`.
    pub(crate) vr_ast_objects: HashMap<ObjectId, Vec<ObjectId>>,
    /// Materialized reflexive AST objects (`RALT`, `RCOND`, `RVAR`, `REF`, `LITER`, values) owned by each `RULE`.
    pub(crate) rule_ast_objects: HashMap<ObjectId, Vec<ObjectId>>,

    /// Declarative embedded verification test cases (`Name:TEST(...)`, v3.5).
    pub(crate) tests: BTreeMap<String, TestCaseAst>,
    /// Persistent rule-transaction provenance keyed by `FactId` (v3.5).
    pub(crate) fact_provenance: HashMap<FactId, FactProvenance>,
    /// DB-stored `CUSTOM_PRIMITIVE` plugins (`Name:PRIMITIVE(...)`, Stage 9C / `B-8`).
    pub(crate) custom_primitives: BTreeMap<String, CustomPrimitiveDef>,
    /// Optional per-fact temporal intervals & TTL (`@VALID`/`@TTL`, Stage 9D).
    pub(crate) fact_temporal: HashMap<FactId, TemporalMeta>,
    /// Optional per-fact 5-factor confidence calibration (`@CONF`, Stage 9D).
    pub(crate) fact_confidence: HashMap<FactId, FactConfidence>,
    /// Optional explicit vector embeddings keyed by `ObjectId` (Stage 9D).
    pub(crate) embeddings: HashMap<ObjectId, EmbeddingRecord>,
    /// Cryptographic actor registry, Human-vs-Machine proposals & signed Ed25519 ledger (Stage 11).
    pub(crate) trust: TrustStore,
    /// 4-beat AI2DTab dialog workspace state (`L1 -> L2 -> L3 -> L4`, Stage 12).
    pub(crate) dialog4: Dialog4State,

    pub(crate) undo_log: UndoLog,
    pub(crate) tx_active: bool,
    pub(crate) active_events: Vec<FactId>,
}

impl Default for Network {
    fn default() -> Self {
        Self::new()
    }
}

impl Network {
    /// Creates a new semantic network pre-populated with the immutable `Nucleo` metamodel (v3.0 mode).
    pub fn new() -> Self {
        Self::with_config(NucleoConfig::default()).expect("Nucleo bootstrap must never fail")
    }

    /// Creates a new semantic network with explicit `NucleoConfig`.
    pub fn with_config(config: NucleoConfig) -> AbrialResult<Self> {
        let mut net = Self {
            config,
            nucleo: None,
            next_obj_id: 1,
            next_fact_id: 1,
            objects: BTreeMap::new(),
            classes: BTreeMap::new(),
            class_by_name: BTreeMap::new(),
            links: BTreeMap::new(),
            link_by_name: BTreeMap::new(),
            global_dict: BTreeMap::new(),
            local_dict: BTreeMap::new(),
            facts: BTreeMap::new(),
            facts_by_link: BTreeMap::new(),
            aspect_obj_index: HashMap::new(),
            aspect_val_index: HashMap::new(),
            obj_facts: HashMap::new(),
            associations: BTreeMap::new(),
            rules: BTreeMap::new(),
            rules_by_predicate: HashMap::new(),
            neg_rules_by_predicate: HashMap::new(),
            rule_by_name: BTreeMap::new(),
            link_key_objects: HashMap::new(),
            vr_ast_objects: HashMap::new(),
            rule_ast_objects: HashMap::new(),
            tests: BTreeMap::new(),
            fact_provenance: HashMap::new(),
            custom_primitives: BTreeMap::new(),
            fact_temporal: HashMap::new(),
            fact_confidence: HashMap::new(),
            embeddings: HashMap::new(),
            trust: TrustStore::default(),
            dialog4: Dialog4State::default(),
            undo_log: UndoLog::new(),
            tx_active: false,
            active_events: Vec::new(),
        };
        let ids = bootstrap_nucleo(&mut net)?;
        net.nucleo = Some(ids.clone());
        net.emit_nucleo_reflexive_facts(&ids)?;
        Ok(net)
    }

    pub fn config(&self) -> NucleoConfig {
        self.config
    }

    pub fn nucleo(&self) -> &NucleoIds {
        self.nucleo
            .as_ref()
            .expect("Nucleo is always initialized after construction")
    }

    /// Returns `true` if `id` is a Nucleo object, a schema/AST descriptor (`CLASS`, `LINK`, `SLOT`,
    /// `RULE`, `KEY_`, `ALT`, `COND`, `RALT`, `RCOND`, `VARI`, `RVAR`, `REF`, `LITER`), or a scalar
    /// value whose only incident facts belong to auto-materialized reflexive Nucleo relations.
    pub fn is_meta_object(&self, id: ObjectId) -> bool {
        let Some(rec) = self.objects.get(&id) else {
            return false;
        };
        if rec.is_nucleo {
            return true;
        }
        let nuc = self.nucleo();
        if nuc.is_meta_class(rec.class_id) {
            return true;
        }
        if rec.value.is_some() {
            if let Some(inc) = self.obj_facts.get(&id) {
                if !inc.is_empty()
                    && inc.iter().all(|&(fid, _)| {
                        self.facts
                            .get(&fid)
                            .is_some_and(|f| f.is_nucleo || nuc.is_auto_reflexive_link(f.link_id))
                    })
                {
                    return true;
                }
            }
        }
        false
    }

    pub fn stats(&self) -> NetworkStats {
        let nuc = self.nucleo();
        NetworkStats {
            total_classes: self.classes.len(),
            user_classes: self.classes.values().filter(|c| !c.is_nucleo).count(),
            total_links: self.links.len(),
            user_links: self.links.values().filter(|l| !l.is_nucleo).count(),
            total_objects: self.objects.len(),
            user_objects: self
                .objects
                .values()
                .filter(|o| !self.is_meta_object(o.id))
                .count(),
            total_facts: self.facts.len(),
            user_facts: self
                .facts
                .values()
                .filter(|f| !f.is_nucleo && !f.is_event && !nuc.is_auto_reflexive_link(f.link_id))
                .count(),
            associations: self.associations.len(),
            rules: self.rules.len(),
        }
    }

    /// Returns Abrial v3.0 metadata annotations (`NICKNAME` / `COMMENT`) stored in the network.
    pub fn v3_metadata(&self) -> Vec<(String, String, String)> {
        let nuc = self.nucleo();
        let mut out = Vec::new();
        for (rel_name, rel_opt) in [("NICKNAME", nuc.rel_nickname), ("COMMENT", nuc.rel_comment)] {
            let Some(lid) = rel_opt else { continue };
            for fid in self.facts_of_link(lid) {
                let Some(f) = self.fact(fid) else { continue };
                if f.is_nucleo || f.args.len() < 2 {
                    continue;
                }
                let target = self.display_object(f.args[0]);
                let text = self
                    .object(f.args[1])
                    .and_then(|o| o.value.as_ref())
                    .map(|v| v.to_abrial_string())
                    .unwrap_or_else(|| self.display_object(f.args[1]));
                out.push((rel_name.to_string(), target, text));
            }
        }
        out
    }

    // -------------------------------------------------------------------------
    // ID Allocation & Bootstrap helpers
    // -------------------------------------------------------------------------

    fn alloc_obj_id(&mut self) -> ObjectId {
        let id = ObjectId::new(self.next_obj_id).expect("ObjectId overflow");
        self.next_obj_id += 1;
        id
    }

    fn alloc_fact_id(&mut self) -> FactId {
        let id = FactId::new(self.next_fact_id).expect("FactId overflow");
        self.next_fact_id += 1;
        id
    }

    pub(crate) fn register_bootstrap_class(&mut self, name: &str, categ: Categ) -> ObjectId {
        let id = self.alloc_obj_id();
        let placeholder_class = id;
        let rec = ObjectRecord {
            id,
            class_id: placeholder_class,
            name: Some(name.to_string()),
            parent_scope: None,
            value: None,
            is_nucleo: true,
        };
        self.objects.insert(id, rec);
        self.classes.insert(
            id,
            ClassDef {
                id,
                name: name.to_string(),
                categ,
                columns: Vec::new(),
                genlk_name: None,
                genlk_id: None,
                parents: Vec::new(),
                is_nucleo: true,
            },
        );
        self.class_by_name.insert(name.to_string(), id);
        id
    }

    pub(crate) fn fix_bootstrap_class_descriptors(&mut self, class_meta_id: ObjectId) {
        let class_ids: Vec<ObjectId> = self.classes.keys().copied().collect();
        for cid in class_ids {
            if let Some(obj) = self.objects.get_mut(&cid) {
                obj.class_id = class_meta_id;
                if let Some(name) = obj.name.clone() {
                    self.global_dict.insert((class_meta_id, name), cid);
                }
            }
        }
    }

    pub(crate) fn register_bootstrap_item(&mut self, class_id: ObjectId, name: &str) -> ObjectId {
        let id = self.alloc_obj_id();
        let rec = ObjectRecord {
            id,
            class_id,
            name: Some(name.to_string()),
            parent_scope: None,
            value: None,
            is_nucleo: true,
        };
        self.objects.insert(id, rec);
        self.global_dict.insert((class_id, name.to_string()), id);
        id
    }

    pub(crate) fn add_bootstrap_isa(&mut self, sub: ObjectId, sup: ObjectId) {
        if let Some(c) = self.classes.get_mut(&sub) {
            if !c.parents.contains(&sup) {
                c.parents.push(sup);
            }
        }
    }

    pub(crate) fn set_bootstrap_genlk(
        &mut self,
        class_id: ObjectId,
        link_name: &str,
        link_id: ObjectId,
    ) {
        if let Some(c) = self.classes.get_mut(&class_id) {
            c.genlk_name = Some(link_name.to_string());
            c.genlk_id = Some(link_id);
        }
        if let Some(ldef) = self.links.get_mut(&link_id) {
            for asp in &mut ldef.aspects {
                if asp.form.domain_class == class_id {
                    asp.form.is_local = true;
                }
            }
        }
    }

    fn create_bootstrap_str(&mut self, str_cls: ObjectId, text: &str) -> ObjectId {
        let id = self.alloc_obj_id();
        let rec = ObjectRecord {
            id,
            class_id: str_cls,
            name: None,
            parent_scope: None,
            value: Some(Value::Str(text.to_string())),
            is_nucleo: true,
        };
        self.objects.insert(id, rec);
        id
    }

    pub(crate) fn register_bootstrap_link(
        &mut self,
        link_meta_id: ObjectId,
        slot_meta_id: ObjectId,
        name: &str,
        ltype: LinkType,
        aspects_in: Vec<AspectInput>,
    ) -> ObjectId {
        let id = self.alloc_obj_id();
        let rec = ObjectRecord {
            id,
            class_id: link_meta_id,
            name: Some(name.to_string()),
            parent_scope: None,
            value: None,
            is_nucleo: true,
        };
        self.objects.insert(id, rec);
        self.global_dict
            .insert((link_meta_id, name.to_string()), id);

        let mut aspects = Vec::with_capacity(aspects_in.len());
        for (idx, a) in aspects_in.into_iter().enumerate() {
            let slot_id = self.alloc_obj_id();
            let domain_name = self
                .classes
                .get(&a.domain_class)
                .map(|c| c.name.clone())
                .unwrap_or_else(|| "TOBJ".to_string());
            let is_poly = self
                .classes
                .get(&a.domain_class)
                .map(|c| c.categ == Categ::Super)
                .unwrap_or(false);
            let slot_rec = ObjectRecord {
                id: slot_id,
                class_id: slot_meta_id,
                name: Some(a.name.clone()),
                parent_scope: Some(id),
                value: None,
                is_nucleo: true,
            };
            self.objects.insert(slot_id, slot_rec);
            self.local_dict
                .insert((id, slot_meta_id, a.name.clone()), slot_id);
            aspects.push(AspectDef {
                id: slot_id,
                name: a.name,
                index: idx,
                form: AspectForm {
                    aspect_type: a.aspect_type,
                    hold: a.hold,
                    is_ref: a.is_ref,
                    is_source: a.is_source,
                    domain_class: a.domain_class,
                    domain_name,
                    is_poly,
                    is_local: false,
                },
                param_names: a.param_names,
            });
        }

        self.links.insert(
            id,
            LinkDef {
                id,
                name: name.to_string(),
                ltype,
                aspects,
                keys: Vec::new(),
                is_nucleo: true,
            },
        );
        self.link_by_name.insert(name.to_string(), id);
        id
    }

    pub(crate) fn emit_nucleo_reflexive_facts(&mut self, ids: &NucleoIds) -> AbrialResult<()> {
        // Emit CATEG, ISA, and GENLK facts for all core classes.
        let class_snapshots: Vec<(ObjectId, Categ, Vec<ObjectId>, Option<ObjectId>)> = self
            .classes
            .values()
            .map(|c| (c.id, c.categ, c.parents.clone(), c.genlk_id))
            .collect();
        for (cid, categ, parents, genlk_id) in class_snapshots {
            self.insert_fact_raw(ids.rel_categ, vec![cid, ids.categ_obj(categ)], true, false)?;
            for p in parents {
                self.insert_fact_raw(ids.rel_isa, vec![cid, p], true, false)?;
            }
            if let Some(glid) = genlk_id {
                self.insert_fact_raw(ids.rel_genlk, vec![cid, glid], true, false)?;
            }
        }

        // Emit NAME facts for core global named objects (`CLASS`, `LINK`, `ATYPE`, `CATEG`, `LTYPE`).
        let bootstrap_named: Vec<(ObjectId, ObjectId, String)> = self
            .objects
            .values()
            .filter_map(|o| {
                if o.is_nucleo && o.parent_scope.is_none() && o.value.is_none() {
                    o.name.as_ref().map(|n| (o.class_id, o.id, n.clone()))
                } else {
                    None
                }
            })
            .collect();
        for (cls_id, obj_id, name) in bootstrap_named {
            let name_str = self.create_bootstrap_str(ids.str_cls, &name);
            self.insert_fact_raw(ids.rel_name, vec![cls_id, name_str, obj_id], true, false)?;
        }

        // Emit LTYPE, SL_LK, ANAME, DOMAIN, ATYPE, HOLD, SOUR, POLY, LOCAL facts for all core links.
        let link_snapshots: Vec<LinkDef> = self.links.values().cloned().collect();
        for ldef in link_snapshots {
            self.insert_fact_raw(
                ids.rel_ltype,
                vec![ldef.id, ids.ltype_obj(ldef.ltype)],
                true,
                false,
            )?;
            for asp in &ldef.aspects {
                self.insert_fact_raw(ids.rel_sl_lk, vec![ldef.id, asp.id], true, false)?;
                let asp_str = self.create_bootstrap_str(ids.str_cls, &asp.name);
                self.insert_fact_raw(ids.rel_aname, vec![ldef.id, asp_str, asp.id], true, false)?;
                self.insert_fact_raw(
                    ids.rel_domain,
                    vec![asp.id, asp.form.domain_class],
                    true,
                    false,
                )?;
                self.insert_fact_raw(
                    ids.rel_atype,
                    vec![asp.id, ids.atype_obj(asp.form.aspect_type)],
                    true,
                    false,
                )?;
                if asp.form.hold {
                    self.insert_fact_raw(ids.rel_hold, vec![asp.id], true, false)?;
                }
                if asp.form.is_source {
                    self.insert_fact_raw(ids.rel_sour, vec![asp.id], true, false)?;
                }
                if asp.form.is_poly {
                    self.insert_fact_raw(ids.rel_poly, vec![asp.id], true, false)?;
                }
                if asp.form.is_local {
                    self.insert_fact_raw(ids.rel_local, vec![asp.id], true, false)?;
                }
            }
        }
        Ok(())
    }

    // -------------------------------------------------------------------------
    // Schema & Reflexive Metamodel API
    // -------------------------------------------------------------------------

    pub fn class_id(&self, name: &str) -> Option<ObjectId> {
        self.class_by_name.get(name).copied()
    }

    pub fn class_def(&self, id: ObjectId) -> Option<&ClassDef> {
        self.classes.get(&id)
    }

    pub fn link_id(&self, name: &str) -> Option<ObjectId> {
        self.link_by_name.get(name).copied()
    }

    pub fn link_def(&self, id: ObjectId) -> Option<&LinkDef> {
        self.links.get(&id)
    }

    pub fn object(&self, id: ObjectId) -> Option<&ObjectRecord> {
        self.objects.get(&id)
    }

    pub fn objects(&self) -> impl Iterator<Item = &ObjectRecord> {
        self.objects.values()
    }

    pub fn fact(&self, id: FactId) -> Option<&FactRecord> {
        self.facts.get(&id)
    }

    pub fn classes(&self) -> impl Iterator<Item = &ClassDef> {
        self.classes.values()
    }

    pub fn links(&self) -> impl Iterator<Item = &LinkDef> {
        self.links.values()
    }

    pub fn facts(&self) -> impl Iterator<Item = &FactRecord> {
        self.facts.values()
    }

    pub fn associations(&self) -> impl Iterator<Item = &AssociationDef> {
        self.associations.values()
    }

    pub fn rules(&self) -> impl Iterator<Item = &RuleDef> {
        self.rules.values()
    }

    /// Checks whether `sub` is equal to `sup`, or `sup` is `TOBJ`, or `sub` inherits from `sup` via `ISA`.
    pub fn is_subclass_of(&self, sub: ObjectId, sup: ObjectId) -> bool {
        if sub == sup {
            return true;
        }
        if let Some(nuc) = &self.nucleo {
            if sup == nuc.tobj {
                return true;
            }
        }
        let mut visited = HashSet::new();
        let mut queue = VecDeque::new();
        queue.push_back(sub);
        visited.insert(sub);
        while let Some(curr) = queue.pop_front() {
            if let Some(cdef) = self.classes.get(&curr) {
                for &parent in &cdef.parents {
                    if parent == sup {
                        return true;
                    }
                    if visited.insert(parent) {
                        queue.push_back(parent);
                    }
                }
            }
        }
        false
    }

    /// Returns all transitive superclasses of `class_id` (excluding `TOBJ` unless directly listed).
    pub fn superclasses(&self, class_id: ObjectId) -> Vec<ObjectId> {
        let mut result = Vec::new();
        let mut visited = HashSet::new();
        let mut queue = VecDeque::new();
        if let Some(cdef) = self.classes.get(&class_id) {
            for &p in &cdef.parents {
                if visited.insert(p) {
                    queue.push_back(p);
                }
            }
        }
        while let Some(curr) = queue.pop_front() {
            result.push(curr);
            if let Some(cdef) = self.classes.get(&curr) {
                for &p in &cdef.parents {
                    if visited.insert(p) {
                        queue.push_back(p);
                    }
                }
            }
        }
        result
    }

    /// Defines or updates a user `CLASS` and registers its reflexive descriptor facts.
    pub fn define_class(
        &mut self,
        name: &str,
        columns: Vec<ClassColumnSpec>,
        genlk_name: Option<String>,
    ) -> AbrialResult<ObjectId> {
        if let Some(&existing_id) = self.class_by_name.get(name) {
            let is_nuc = self.classes[&existing_id].is_nucleo;
            if is_nuc {
                return Err(AbrialError::ImmutableNucleo(format!(
                    "cannot redefine Nucleo class '{name}'"
                )));
            }
            if let Some(cdef) = self.classes.get_mut(&existing_id) {
                if !columns.is_empty() {
                    cdef.columns = columns;
                }
                if genlk_name.is_some() {
                    cdef.genlk_name = genlk_name;
                }
            }
            return Ok(existing_id);
        }

        let class_meta = self.nucleo().class;
        let rel_categ = self.nucleo().rel_categ;
        let categ_item = self.nucleo().categ_item;

        let id = self.alloc_obj_id();
        let rec = ObjectRecord {
            id,
            class_id: class_meta,
            name: Some(name.to_string()),
            parent_scope: None,
            value: None,
            is_nucleo: false,
        };
        self.objects.insert(id, rec);
        self.global_dict.insert((class_meta, name.to_string()), id);
        self.classes.insert(
            id,
            ClassDef {
                id,
                name: name.to_string(),
                categ: Categ::Item,
                columns,
                genlk_name,
                genlk_id: None,
                parents: Vec::new(),
                is_nucleo: false,
            },
        );
        self.class_by_name.insert(name.to_string(), id);

        // Reflexive CATEG (default ITEM) and NAME(CLASS, name, id) facts.
        let rel_name = self.nucleo().rel_name;
        self.insert_fact_raw(rel_categ, vec![id, categ_item], false, false)?;
        let name_str = self.create_value_object(Value::Str(name.to_string()));
        self.insert_fact_raw(rel_name, vec![class_meta, name_str, id], false, false)?;
        Ok(id)
    }

    /// Ensures a class exists (implicit creation on first reference in a `LINK` or `ISA`/`CATEG`).
    pub fn ensure_class(&mut self, name: &str) -> AbrialResult<ObjectId> {
        if let Some(id) = self.class_id(name) {
            Ok(id)
        } else {
            self.define_class(name, Vec::new(), None)
        }
    }

    /// Sets a class's category (`CATEG(Class, SUPER|ITEM|DATA|VALUE)`) and syncs reflexive `CATEG` fact.
    pub fn set_class_categ(&mut self, class_id: ObjectId, categ: Categ) -> AbrialResult<()> {
        let Some(cdef) = self.classes.get(&class_id) else {
            return Err(AbrialError::Schema(format!("unknown class {class_id}")));
        };
        if cdef.is_nucleo {
            return Err(AbrialError::ImmutableNucleo(format!(
                "cannot alter category of Nucleo class '{}'",
                cdef.name
            )));
        }
        let rel_categ = self.nucleo().rel_categ;
        let new_cat_obj = self.nucleo().categ_obj(categ);

        // Retract previous reflexive CATEG fact for this class (since aspect 0 is UNIQ).
        let old_facts: Vec<FactId> = self
            .aspect_obj_index
            .get(&(rel_categ, 0, class_id))
            .cloned()
            .unwrap_or_default();
        for fid in old_facts {
            self.retract_fact_internal(fid, false)?;
        }

        if let Some(cdef_mut) = self.classes.get_mut(&class_id) {
            cdef_mut.categ = categ;
        }
        self.insert_fact_raw(rel_categ, vec![class_id, new_cat_obj], false, false)?;

        // Update `is_poly` on existing aspects referencing this class and sync reflexive `POLY` facts.
        let is_poly = categ == Categ::Super;
        let mut affected_slots = Vec::new();
        for ldef in self.links.values_mut() {
            for asp in &mut ldef.aspects {
                if asp.form.domain_class == class_id {
                    asp.form.is_poly = is_poly;
                    affected_slots.push(asp.id);
                }
            }
        }
        let rel_poly = self.nucleo().rel_poly;
        if is_poly {
            for sid in affected_slots {
                self.insert_fact_raw(rel_poly, vec![sid], false, false)?;
            }
        } else {
            for sid in affected_slots {
                let old_poly: Vec<FactId> = self
                    .aspect_obj_index
                    .get(&(rel_poly, 0, sid))
                    .cloned()
                    .unwrap_or_default();
                for fid in old_poly {
                    self.retract_fact_internal(fid, false)?;
                }
            }
        }
        Ok(())
    }

    /// Adds an `ISA(sub, sup)` inheritance edge with cycle checking and emits the reflexive `ISA` fact.
    pub fn add_isa(&mut self, sub_id: ObjectId, sup_id: ObjectId) -> AbrialResult<()> {
        let Some(sub_def) = self.classes.get(&sub_id) else {
            return Err(AbrialError::Schema(format!("unknown subclass {sub_id}")));
        };
        if !self.classes.contains_key(&sup_id) {
            return Err(AbrialError::Schema(format!("unknown superclass {sup_id}")));
        }
        if sub_def.is_nucleo {
            return Err(AbrialError::ImmutableNucleo(format!(
                "cannot modify ISA of Nucleo class '{}'",
                sub_def.name
            )));
        }
        if sub_id == sup_id || self.is_subclass_of(sup_id, sub_id) {
            return Err(AbrialError::IsaCycle(sub_def.name.clone()));
        }
        if let Some(c) = self.classes.get_mut(&sub_id) {
            if !c.parents.contains(&sup_id) {
                c.parents.push(sup_id);
            }
        }
        let rel_isa = self.nucleo().rel_isa;
        self.insert_fact_raw(rel_isa, vec![sub_id, sup_id], false, false)?;
        Ok(())
    }

    /// Defines an n-ary user relation (`LINK`) with all aspect descriptors, keys, and reflexive facts.
    pub fn define_link(
        &mut self,
        name: &str,
        ltype: LinkType,
        aspects_in: Vec<AspectInput>,
        key_names: Vec<Vec<String>>,
    ) -> AbrialResult<ObjectId> {
        if let Some(&existing) = self.link_by_name.get(name) {
            if self.links[&existing].is_nucleo {
                return Err(AbrialError::ImmutableNucleo(format!(
                    "cannot redefine Nucleo relation '{name}'"
                )));
            }
            return Err(AbrialError::Schema(format!(
                "relation '{name}' is already defined"
            )));
        }
        if aspects_in.is_empty() {
            return Err(AbrialError::Schema(format!(
                "relation '{name}' must have at least one aspect"
            )));
        }

        // Pre-validate all aspect domains and composite KEY references BEFORE inserting any
        // `LINK`/`SLOT` records so failed `define_link` leaves zero corrupted orphan entries.
        let mut validated_domains: Vec<(String, bool)> = Vec::with_capacity(aspects_in.len());
        for a in &aspects_in {
            let Some(dom_def) = self.classes.get(&a.domain_class) else {
                return Err(AbrialError::Schema(format!(
                    "unknown domain class {} for aspect '{}.{}'",
                    a.domain_class, name, a.name
                )));
            };
            let is_poly = dom_def.categ == Categ::Super || a.domain_class == self.nucleo().tobj;
            validated_domains.push((dom_def.name.clone(), is_poly));
        }
        let mut keys = Vec::with_capacity(key_names.len());
        for key_group in &key_names {
            let mut key_indices = Vec::with_capacity(key_group.len());
            for kname in key_group {
                let idx = aspects_in
                    .iter()
                    .position(|a| a.name == *kname)
                    .ok_or_else(|| {
                        AbrialError::Schema(format!(
                            "KEY references unknown aspect '{kname}' in relation '{name}'"
                        ))
                    })?;
                key_indices.push(idx);
            }
            if !key_indices.is_empty() {
                keys.push(key_indices);
            }
        }

        let link_meta = self.nucleo().link;
        let slot_meta = self.nucleo().slot;
        let id = self.alloc_obj_id();
        let rec = ObjectRecord {
            id,
            class_id: link_meta,
            name: Some(name.to_string()),
            parent_scope: None,
            value: None,
            is_nucleo: false,
        };
        self.objects.insert(id, rec);
        self.global_dict.insert((link_meta, name.to_string()), id);

        let mut aspects = Vec::with_capacity(aspects_in.len());
        for (idx, (a, (domain_name, is_poly))) in
            aspects_in.into_iter().zip(validated_domains).enumerate()
        {
            let slot_id = self.alloc_obj_id();
            let slot_rec = ObjectRecord {
                id: slot_id,
                class_id: slot_meta,
                name: Some(a.name.clone()),
                parent_scope: Some(id),
                value: None,
                is_nucleo: false,
            };
            self.objects.insert(slot_id, slot_rec);
            self.local_dict
                .insert((id, slot_meta, a.name.clone()), slot_id);
            aspects.push(AspectDef {
                id: slot_id,
                name: a.name,
                index: idx,
                form: AspectForm {
                    aspect_type: a.aspect_type,
                    hold: a.hold,
                    is_ref: a.is_ref,
                    is_source: a.is_source,
                    domain_class: a.domain_class,
                    domain_name,
                    is_poly,
                    is_local: false,
                },
                param_names: a.param_names,
            });
        }

        let ldef = LinkDef {
            id,
            name: name.to_string(),
            ltype,
            aspects: aspects.clone(),
            keys: keys.clone(),
            is_nucleo: false,
        };
        self.links.insert(id, ldef);
        self.link_by_name.insert(name.to_string(), id);

        // Emit reflexive metamodel facts for the newly defined LINK, its SLOTs, and KEYs.
        let nuc = self.nucleo().clone();
        let link_name_str = self.create_value_object(Value::Str(name.to_string()));
        self.insert_fact_raw(
            nuc.rel_name,
            vec![nuc.link, link_name_str, id],
            false,
            false,
        )?;
        self.insert_fact_raw(nuc.rel_ltype, vec![id, nuc.ltype_obj(ltype)], false, false)?;
        for asp in &aspects {
            self.insert_fact_raw(nuc.rel_sl_lk, vec![id, asp.id], false, false)?;
            let asp_str = self.create_value_object(Value::Str(asp.name.clone()));
            self.insert_fact_raw(nuc.rel_aname, vec![id, asp_str, asp.id], false, false)?;
            self.insert_fact_raw(
                nuc.rel_domain,
                vec![asp.id, asp.form.domain_class],
                false,
                false,
            )?;
            self.insert_fact_raw(
                nuc.rel_atype,
                vec![asp.id, nuc.atype_obj(asp.form.aspect_type)],
                false,
                false,
            )?;
            if asp.form.hold {
                self.insert_fact_raw(nuc.rel_hold, vec![asp.id], false, false)?;
            }
            if asp.form.is_source {
                self.insert_fact_raw(nuc.rel_sour, vec![asp.id], false, false)?;
            }
            if asp.form.is_poly {
                self.insert_fact_raw(nuc.rel_poly, vec![asp.id], false, false)?;
            }
        }
        // Materialize composite `KEY(...)` descriptors into `KEY_`, `KEYS(Link, Key_)`, and `ASPKEY(Slot, Key_)`.
        for key_indices in &keys {
            let key_oid = self.create_data_object(nuc.key_cls)?;
            self.insert_fact_raw(nuc.rel_keys, vec![id, key_oid], false, false)?;
            for &ki in key_indices {
                self.insert_fact_raw(nuc.rel_aspkey, vec![aspects[ki].id, key_oid], false, false)?;
            }
            self.link_key_objects.entry(id).or_default().push(key_oid);
        }

        Ok(id)
    }

    /// Resolves forward `GENLK=RelName` references on classes and marks corresponding local aspects.
    pub fn resolve_genlk_links(&mut self) -> AbrialResult<()> {
        let pending: Vec<(ObjectId, String)> = self
            .classes
            .values()
            .filter_map(|c| {
                if c.genlk_id.is_none() {
                    c.genlk_name.as_ref().map(|g| (c.id, g.clone()))
                } else {
                    None
                }
            })
            .collect();

        let rel_genlk = self.nucleo().rel_genlk;
        let rel_local = self.nucleo().rel_local;

        for (cid, gname) in pending {
            let link_id = self.link_id(&gname).ok_or_else(|| {
                AbrialError::Schema(format!(
                    "CLASS '{}' references unknown GENLK relation '{gname}'",
                    self.classes[&cid].name
                ))
            })?;
            if let Some(cdef) = self.classes.get_mut(&cid) {
                cdef.genlk_id = Some(link_id);
            }
            self.insert_fact_raw(rel_genlk, vec![cid, link_id], false, false)?;

            // Mark the aspect whose domain is `cid` as `is_local = true`.
            let mut local_slots = Vec::new();
            if let Some(ldef) = self.links.get_mut(&link_id) {
                for asp in &mut ldef.aspects {
                    if asp.form.domain_class == cid {
                        asp.form.is_local = true;
                        local_slots.push(asp.id);
                    }
                }
            }
            for sid in local_slots {
                self.insert_fact_raw(rel_local, vec![sid], false, false)?;
            }
        }
        Ok(())
    }

    /// Removes a `GENLK(Class, Link)` local naming relation from a user class, retracting
    /// the reflexive `GENLK` and `LOCAL` facts so the class and link can be cleanly modified or deleted.
    pub fn clear_class_genlk(&mut self, class_id: ObjectId) -> AbrialResult<()> {
        let Some(cdef) = self.classes.get(&class_id).cloned() else {
            return Err(AbrialError::Schema(format!("unknown class {class_id}")));
        };
        if cdef.is_nucleo {
            return Err(AbrialError::ImmutableNucleo(format!(
                "cannot modify GENLK of Nucleo class '{}'",
                cdef.name
            )));
        }
        let rel_genlk = self.nucleo().rel_genlk;
        let rel_local = self.nucleo().rel_local;
        let genlk_fids = self.facts_for_slot_arg(rel_genlk, 0, class_id);
        for fid in genlk_fids {
            let _ = self.retract_fact_internal(fid, false);
        }
        if let Some(old_lid) = cdef.genlk_id {
            let mut cleared_slots = Vec::new();
            if let Some(ldef) = self.links.get_mut(&old_lid) {
                for asp in &mut ldef.aspects {
                    if asp.form.domain_class == class_id && asp.form.is_local {
                        asp.form.is_local = false;
                        cleared_slots.push(asp.id);
                    }
                }
            }
            for sid in cleared_slots {
                let lfids = self.facts_for_slot_arg(rel_local, 0, sid);
                for fid in lfids {
                    let _ = self.retract_fact_internal(fid, false);
                }
            }
        }
        if let Some(cmut) = self.classes.get_mut(&class_id) {
            cmut.genlk_name = None;
            cmut.genlk_id = None;
        }
        Ok(())
    }

    /// Assigns (or reassigns) a `GENLK(Class, Link)` local naming relation on a user class
    /// and synchronizes reflexive `GENLK`/`LOCAL` facts without `UniqViolation` or state corruption.
    pub fn set_class_genlk(&mut self, class_id: ObjectId, link_name: &str) -> AbrialResult<()> {
        let Some(cdef) = self.classes.get(&class_id) else {
            return Err(AbrialError::Schema(format!("unknown class {class_id}")));
        };
        if cdef.is_nucleo {
            return Err(AbrialError::ImmutableNucleo(format!(
                "cannot modify GENLK of Nucleo class '{}'",
                cdef.name
            )));
        }
        if self.link_id(link_name).is_none() {
            return Err(AbrialError::Schema(format!(
                "GENLK on class '{}' references unknown link '{link_name}'",
                cdef.name
            )));
        }
        self.clear_class_genlk(class_id)?;
        if let Some(cmut) = self.classes.get_mut(&class_id) {
            cmut.genlk_name = Some(link_name.to_string());
            cmut.genlk_id = None;
        }
        self.resolve_genlk_links()
    }

    /// Registers a virtual association clause (`VR`), upgrading the link's `ltype` to `Virt`.
    pub fn add_association_clause(&mut self, mut clause: AssociationClause) -> AbrialResult<()> {
        let link_id = self.link_id(&clause.rel_name).ok_or_else(|| {
            AbrialError::Schema(format!(
                "association references undeclared relation '{}'",
                clause.rel_name
            ))
        })?;
        let ldef = self.links[&link_id].clone();
        if clause.head_roles.iter().any(Option::is_some) {
            clause.head_args = reorder_named_args(
                &ldef,
                &clause.head_roles,
                &clause.head_args,
                false,
                self.config.strict_v16,
            )?;
            clause.head_roles.clear();
        }
        let mut normalized_body = Vec::with_capacity(clause.body.len());
        for atom in &clause.body {
            normalized_body.push(normalize_cond_atom(self, atom, false)?);
        }
        clause.body = normalized_body;

        let arity = ldef.arity();
        if clause.head_args.len() != arity {
            return Err(AbrialError::ArityMismatch {
                relation: clause.rel_name.clone(),
                expected: arity,
                actual: clause.head_args.len(),
            });
        }
        if ldef.is_nucleo {
            return Err(AbrialError::ImmutableNucleo(format!(
                "cannot attach association clause to Nucleo relation '{}'",
                clause.rel_name
            )));
        }

        // Update link type to `Virt` and sync reflexive `LTYPE`.
        if self.links[&link_id].ltype != LinkType::Virt {
            self.links.get_mut(&link_id).unwrap().ltype = LinkType::Virt;
            let rel_ltype = self.nucleo().rel_ltype;
            let old: Vec<FactId> = self
                .aspect_obj_index
                .get(&(rel_ltype, 0, link_id))
                .cloned()
                .unwrap_or_default();
            for fid in old {
                self.retract_fact_internal(fid, false)?;
            }
            let virt_obj = self.nucleo().ltype_virt;
            self.insert_fact_raw(rel_ltype, vec![link_id, virt_obj], false, false)?;
        }

        let clause_clone = clause.clone();
        let entry = self
            .associations
            .entry(link_id)
            .or_insert_with(|| AssociationDef {
                link_id,
                link_name: clause.rel_name.clone(),
                clauses: Vec::new(),
            });
        entry.clauses.push(clause);
        self.materialize_vr_clause_ast(link_id, &clause_clone)?;
        Ok(())
    }

    /// Registers a production rule (`RULE`), creates its reflexive descriptor, and indexes LHS predicates.
    pub fn add_rule(&mut self, mut ast: RuleAst) -> AbrialResult<ObjectId> {
        if self.rule_by_name.contains_key(&ast.name) {
            return Err(AbrialError::Schema(format!(
                "rule '{}' is already defined",
                ast.name
            )));
        }
        if self.config.strict_v16
            && (ast.priority != 0
                || !ast.enabled
                || !ast.require.is_empty()
                || !ast.ensure.is_empty())
        {
            return Err(AbrialError::Schema(format!(
                "RULE '{}' uses v3.5 directives (PRIORITY/ENABLED/REQUIRE/ENSURE), which are disabled in strict_v16 mode",
                ast.name
            )));
        }
        // Pilot Stage 0: `ACTOR(owner)` with a plain name is a fresh variable that matches any caller
        // (the same trap as plain object names in rule bodies), so such rules are refused.
        if !self.config.strict_v16 {
            check_actor_singletons(&ast)?;
        }

        // Normalize named-role arguments across LHS, REQUIRE, ENSURE, and RHS alternatives.
        ast.lhs = ast
            .lhs
            .iter()
            .map(|a| normalize_cond_atom(self, a, false))
            .collect::<AbrialResult<Vec<_>>>()?;
        ast.require = ast
            .require
            .iter()
            .map(|a| normalize_cond_atom(self, a, false))
            .collect::<AbrialResult<Vec<_>>>()?;
        ast.ensure = ast
            .ensure
            .iter()
            .map(|a| normalize_cond_atom(self, a, false))
            .collect::<AbrialResult<Vec<_>>>()?;
        let mut norm_alts = Vec::with_capacity(ast.alternatives.len());
        for alt in &ast.alternatives {
            let norm_alt = alt
                .iter()
                .map(|a| normalize_cond_atom(self, a, false))
                .collect::<AbrialResult<Vec<_>>>()?;
            norm_alts.push(norm_alt);
        }
        ast.alternatives = norm_alts;

        let rule_cls = self.nucleo().rule;
        let id = self.alloc_obj_id();
        let rec = ObjectRecord {
            id,
            class_id: rule_cls,
            name: Some(ast.name.clone()),
            parent_scope: None,
            value: None,
            is_nucleo: false,
        };
        self.objects.insert(id, rec);
        self.global_dict.insert((rule_cls, ast.name.clone()), id);

        // Index rule under its triggering LHS predicates:
        // if a rule handles transient Event(s) (e.g. `IsLen`, `DoLess`, `Transfer`), trigger ONLY
        // on those Event predicates so mutating helper REAL facts inside the handler does not re-fire
        // the same in-flight event (`rules.htm:92-93, 115-130`).
        let mut real_pred_ids = Vec::new();
        let mut event_pred_ids = Vec::new();
        let mut neg_pred_ids = Vec::new();
        let strict_v16 = self.config.strict_v16;
        for atom in &ast.lhs {
            // Built-in primitives (respecting `strict_v16` for v3.0 `MOD`/`STRLEN`/2-ary `NAME`) are never Event triggers.
            if PrimitiveOp::resolve_for_call_with_config(
                &atom.rel_name,
                atom.args.len(),
                strict_v16,
            )
            .is_some()
            {
                continue;
            }
            let pid = if let Some(lid) = self.link_id(&atom.rel_name) {
                lid
            } else {
                // Implicitly register transient Event relation (`rules.htm:92-93`, e.g., `IsLen`, `DoLess`).
                let tobj = self.nucleo().tobj;
                let aspects = (0..atom.args.len())
                    .map(|i| AspectInput {
                        name: format!("arg{}", i + 1),
                        param_names: Vec::new(),
                        aspect_type: AspectType::Set,
                        hold: false,
                        is_ref: true,
                        is_source: false,
                        domain_class: tobj,
                    })
                    .collect();
                self.define_link(&atom.rel_name, LinkType::Event, aspects, Vec::new())?
            };
            // Negated LHS atoms (`~Rel(...)`) are guards for positive firing and triggers for retraction.
            if atom.quantifier == Quantifier::Neg {
                if self.links[&pid].ltype == LinkType::Real && !neg_pred_ids.contains(&pid) {
                    neg_pred_ids.push(pid);
                }
                continue;
            }
            match self.links[&pid].ltype {
                LinkType::Event => {
                    if !event_pred_ids.contains(&pid) {
                        event_pred_ids.push(pid);
                    }
                }
                LinkType::Real | LinkType::Virt => {
                    if !real_pred_ids.contains(&pid) {
                        real_pred_ids.push(pid);
                    }
                }
                LinkType::Prim => {}
            }
        }
        let pred_ids = if event_pred_ids.is_empty() {
            real_pred_ids
        } else {
            event_pred_ids
        };
        // Also ensure any transient Event relations referenced in RHS actions exist.
        for alt in &ast.alternatives {
            for act in alt {
                if PrimitiveOp::resolve_for_call_with_config(
                    &act.rel_name,
                    act.args.len(),
                    strict_v16,
                )
                .is_some()
                {
                    continue;
                }
                if self.link_id(&act.rel_name).is_none() {
                    let tobj = self.nucleo().tobj;
                    let aspects = (0..act.args.len())
                        .map(|i| AspectInput {
                            name: format!("arg{}", i + 1),
                            param_names: Vec::new(),
                            aspect_type: AspectType::Set,
                            hold: false,
                            is_ref: true,
                            is_source: false,
                            domain_class: tobj,
                        })
                        .collect();
                    self.define_link(&act.rel_name, LinkType::Event, aspects, Vec::new())?;
                }
            }
        }

        for pid in pred_ids {
            self.rules_by_predicate.entry(pid).or_default().push(id);
        }
        for pid in neg_pred_ids {
            self.neg_rules_by_predicate.entry(pid).or_default().push(id);
        }

        let rname = ast.name.clone();
        let ast_clone = ast.clone();
        self.rules.insert(
            id,
            RuleDef {
                id,
                name: rname.clone(),
                ast,
                is_nucleo: false,
            },
        );
        self.rule_by_name.insert(rname.clone(), id);
        let nuc = self.nucleo().clone();
        let rname_str = self.create_value_object(Value::Str(rname));
        self.insert_fact_raw(nuc.rel_name, vec![nuc.rule, rname_str, id], false, false)?;
        self.materialize_rule_ast(id, &ast_clone)?;
        Ok(id)
    }

    /// Updates a production rule's execution priority (higher runs earlier; ties break by name).
    pub fn set_rule_priority(&mut self, name: &str, priority: i32) -> AbrialResult<()> {
        let rid = *self
            .rule_by_name
            .get(name)
            .ok_or_else(|| AbrialError::Schema(format!("unknown rule '{name}'")))?;
        let rdef = self
            .rules
            .get_mut(&rid)
            .ok_or_else(|| AbrialError::Schema(format!("unknown rule '{name}'")))?;
        if rdef.is_nucleo {
            return Err(AbrialError::ImmutableNucleo(format!(
                "cannot modify Nucleo rule '{name}'"
            )));
        }
        rdef.ast.priority = priority;
        Ok(())
    }

    /// Enables or disables a production rule without deleting its definition.
    pub fn set_rule_enabled(&mut self, name: &str, enabled: bool) -> AbrialResult<()> {
        let rid = *self
            .rule_by_name
            .get(name)
            .ok_or_else(|| AbrialError::Schema(format!("unknown rule '{name}'")))?;
        let rdef = self
            .rules
            .get_mut(&rid)
            .ok_or_else(|| AbrialError::Schema(format!("unknown rule '{name}'")))?;
        if rdef.is_nucleo {
            return Err(AbrialError::ImmutableNucleo(format!(
                "cannot modify Nucleo rule '{name}'"
            )));
        }
        rdef.ast.enabled = enabled;
        Ok(())
    }

    /// Registers a declarative embedded `TEST` case (replaces any prior test with the same name).
    pub fn add_test(&mut self, tc: TestCaseAst) -> AbrialResult<()> {
        if self.config.strict_v16 {
            return Err(AbrialError::Schema(format!(
                "TEST '{}' is disabled in strict_v16 mode",
                tc.name
            )));
        }
        self.tests.insert(tc.name.clone(), tc);
        Ok(())
    }

    /// Iterates over all declarative embedded `TEST` cases in deterministic name order.
    pub fn tests(&self) -> impl Iterator<Item = &TestCaseAst> {
        self.tests.values()
    }

    /// Removes a declarative embedded `TEST` case by name.
    pub fn delete_test(&mut self, name: &str) -> bool {
        self.tests.remove(name).is_some()
    }

    /// Registers or updates a DB-stored `CUSTOM_PRIMITIVE` plugin (`Name:PRIMITIVE(...)`),
    /// materializing it as a `LinkType::Prim` relation in the Nucleo metamodel so it can be
    /// queried directly and called from `VR` clauses and `RULE` LHS/RHS.
    pub fn define_custom_primitive(&mut self, def: CustomPrimitiveDef) -> AbrialResult<ObjectId> {
        if self.config.strict_v16 {
            return Err(AbrialError::Schema(format!(
                "CUSTOM_PRIMITIVE '{}' is disabled in strict_v16 mode",
                def.name
            )));
        }
        validate_custom_primitive(&def)?;
        if PrimitiveOp::from_name(&def.name).is_some() {
            return Err(AbrialError::Schema(format!(
                "cannot redefine built-in primitive '{}'",
                def.name
            )));
        }
        // If updating an existing custom primitive, remove its previous LinkDef first.
        if self.custom_primitives.contains_key(&def.name) {
            let _ = self.delete_link(&def.name);
        } else if let Some(existing_lid) = self.link_id(&def.name) {
            let ltype = self.links[&existing_lid].ltype;
            return Err(AbrialError::Schema(format!(
                "relation '{}' already exists with type {}",
                def.name, ltype
            )));
        }

        let mut aspects = Vec::with_capacity(def.inputs.len() + 1);
        for inp in &def.inputs {
            let dom_id = self.ensure_class(&inp.domain_name)?;
            aspects.push(AspectInput {
                name: inp.name.clone(),
                param_names: Vec::new(),
                aspect_type: AspectType::Uniq,
                hold: false,
                is_ref: true,
                is_source: true,
                domain_class: dom_id,
            });
        }
        let out_dom = self.ensure_class(&def.output.domain_name)?;
        aspects.push(AspectInput {
            name: def.output.name.clone(),
            param_names: Vec::new(),
            aspect_type: AspectType::Target,
            hold: false,
            is_ref: false,
            is_source: false,
            domain_class: out_dom,
        });

        let lid = self.define_link(&def.name, LinkType::Prim, aspects, Vec::new())?;
        self.custom_primitives.insert(def.name.clone(), def);
        Ok(lid)
    }

    /// Looks up a registered `CUSTOM_PRIMITIVE` plugin by name.
    pub fn custom_primitive(&self, name: &str) -> Option<&CustomPrimitiveDef> {
        self.custom_primitives.get(name)
    }

    /// Iterates over all DB-stored `CUSTOM_PRIMITIVE` plugins in deterministic name order.
    pub fn custom_primitives(&self) -> impl Iterator<Item = &CustomPrimitiveDef> {
        self.custom_primitives.values()
    }

    /// Deletes a registered `CUSTOM_PRIMITIVE` plugin and its `LinkType::Prim` descriptor.
    pub fn delete_custom_primitive(&mut self, name: &str) -> AbrialResult<()> {
        if self.custom_primitives.remove(name).is_none() {
            return Err(AbrialError::Schema(format!(
                "custom primitive '{name}' not found"
            )));
        }
        if self.link_id(name).is_some() {
            self.delete_link(name)?;
        }
        Ok(())
    }

    /// Records or updates the rule-transaction provenance for `fid`.
    pub(crate) fn set_fact_provenance(&mut self, fid: FactId, prov: FactProvenance) {
        let prev = self.fact_provenance.insert(fid, prov);
        if self.tx_active {
            self.undo_log
                .push(UndoEntry::RestoreFactProvenance { id: fid, prev });
        }
    }

    pub(crate) fn set_fact_temporal_internal(&mut self, fid: FactId, meta: Option<TemporalMeta>) {
        let prev = match meta {
            Some(m) => self.fact_temporal.insert(fid, m),
            None => self.fact_temporal.remove(&fid),
        };
        if self.tx_active {
            self.undo_log
                .push(UndoEntry::RestoreFactTemporal { id: fid, prev });
        }
    }

    pub(crate) fn set_fact_confidence_internal(
        &mut self,
        fid: FactId,
        conf: Option<FactConfidence>,
    ) {
        let prev = match conf {
            Some(c) => self.fact_confidence.insert(fid, c),
            None => self.fact_confidence.remove(&fid),
        };
        if self.tx_active {
            self.undo_log
                .push(UndoEntry::RestoreFactConfidence { id: fid, prev });
        }
    }

    fn emit_ast_quantifier(&mut self, cond_oid: ObjectId, q: Quantifier) -> AbrialResult<()> {
        let nuc = self.nucleo().clone();
        match q {
            Quantifier::None => {}
            Quantifier::Neg => {
                self.insert_fact_raw(nuc.rel_neg, vec![cond_oid], false, false)?;
            }
            Quantifier::Once => {
                self.insert_fact_raw(nuc.rel_once, vec![cond_oid], false, false)?;
            }
            Quantifier::Rep => {
                self.insert_fact_raw(nuc.rel_rep, vec![cond_oid], false, false)?;
            }
        }
        Ok(())
    }

    fn get_or_create_ast_var(
        &mut self,
        scope_owner: ObjectId,
        var_class: ObjectId,
        var_name_link: ObjectId,
        var_name: &str,
        tracked: &mut Vec<ObjectId>,
    ) -> AbrialResult<ObjectId> {
        if let Some(&existing) =
            self.local_dict
                .get(&(scope_owner, var_class, var_name.to_string()))
        {
            return Ok(existing);
        }
        let var_oid = self.get_or_create_local_item(scope_owner, var_class, var_name)?;
        let name_str = self.create_value_object(Value::Str(var_name.to_string()));
        self.insert_fact_raw(
            var_name_link,
            vec![scope_owner, name_str, var_oid],
            false,
            false,
        )?;
        tracked.push(var_oid);
        Ok(var_oid)
    }

    fn materialize_ast_term(
        &mut self,
        term: &TermAst,
        scope_owner: ObjectId,
        var_class: ObjectId,
        var_name_link: ObjectId,
        tracked: &mut Vec<ObjectId>,
    ) -> AbrialResult<(ObjectId, bool)> {
        let nuc = self.nucleo().clone();
        match term {
            TermAst::Int(i) => {
                let val_oid = self.create_value_object(Value::Int(*i));
                let lit_oid = self.create_data_object(nuc.liter)?;
                self.insert_fact_raw(nuc.rel_lval, vec![lit_oid, val_oid], false, false)?;
                tracked.push(lit_oid);
                Ok((lit_oid, false))
            }
            TermAst::Num(n) => {
                let val_oid = self.create_value_object(Value::num(*n));
                let lit_oid = self.create_data_object(nuc.liter)?;
                self.insert_fact_raw(nuc.rel_lval, vec![lit_oid, val_oid], false, false)?;
                tracked.push(lit_oid);
                Ok((lit_oid, false))
            }
            TermAst::Str(s) => {
                let val_oid = self.create_value_object(Value::Str(s.clone()));
                let lit_oid = self.create_data_object(nuc.liter)?;
                self.insert_fact_raw(nuc.rel_lval, vec![lit_oid, val_oid], false, false)?;
                tracked.push(lit_oid);
                Ok((lit_oid, false))
            }
            TermAst::StructId { id: raw, .. } => {
                let ref_oid = self.create_data_object(nuc.ref_cls)?;
                if let Some(target_oid) =
                    ObjectId::new(*raw).filter(|id| self.objects.contains_key(id))
                {
                    self.insert_fact_raw(nuc.rel_robj, vec![ref_oid, target_oid], false, false)?;
                }
                tracked.push(ref_oid);
                Ok((ref_oid, false))
            }
            TermAst::Ident {
                path,
                class_qualifier,
            } => {
                if class_qualifier.is_none() && path.len() == 1 {
                    let var_oid = self.get_or_create_ast_var(
                        scope_owner,
                        var_class,
                        var_name_link,
                        &path[0],
                        tracked,
                    )?;
                    Ok((var_oid, true))
                } else {
                    let ref_oid = self.create_data_object(nuc.ref_cls)?;
                    let target_opt = if let Some(qname) = class_qualifier {
                        self.class_id(qname).and_then(|cid| {
                            if cid == nuc.class && path.len() == 1 {
                                self.class_id(&path[0])
                            } else if cid == nuc.link && path.len() == 1 {
                                self.link_id(&path[0])
                            } else if path.len() == 1 {
                                self.find_item(cid, &path[0])
                            } else {
                                self.find_existing_path(path, cid)
                            }
                        })
                    } else {
                        self.find_existing_path(path, nuc.tobj)
                    };
                    if let Some(target_oid) = target_opt {
                        self.insert_fact_raw(
                            nuc.rel_robj,
                            vec![ref_oid, target_oid],
                            false,
                            false,
                        )?;
                    }
                    tracked.push(ref_oid);
                    Ok((ref_oid, false))
                }
            }
        }
    }

    fn find_existing_path(&self, path: &[String], class_id: ObjectId) -> Option<ObjectId> {
        if path.is_empty() {
            return None;
        }
        if path.len() == 1 {
            return self.find_item(class_id, &path[0]);
        }
        let mut curr: Option<ObjectId> = None;
        for (i, seg) in path.iter().enumerate() {
            if i == 0 {
                curr = self
                    .global_dict
                    .iter()
                    .find(|((_, n), _)| n == seg)
                    .map(|(_, &id)| id);
            } else if let Some(parent) = curr {
                curr = self
                    .local_dict
                    .iter()
                    .find(|((p, _, n), _)| *p == parent && n == seg)
                    .map(|(_, &id)| id);
            }
        }
        curr
    }

    /// Reflexively materializes a VR Horn clause into Nucleo `ALT`/`COND`/`VARI`/`REF`/`LITER`
    /// objects and `ALTS`/`ALVA`/`VNAME`/`VARIS`/`CONDI`/`PRED`/`MEMS`/`ROBJ`/`LVAL`/`NEG`/`ONCE`/`REP` facts.
    fn materialize_vr_clause_ast(
        &mut self,
        link_id: ObjectId,
        clause: &AssociationClause,
    ) -> AbrialResult<()> {
        let nuc = self.nucleo().clone();
        let slot_ids: Vec<ObjectId> = self.links[&link_id].aspects.iter().map(|a| a.id).collect();
        let mut tracked = Vec::new();

        let alt_oid = self.create_data_object(nuc.alt)?;
        tracked.push(alt_oid);
        self.insert_fact_raw(nuc.rel_alts, vec![link_id, alt_oid], false, false)?;

        for (idx, hterm) in clause.head_args.iter().enumerate() {
            if let Some(vname) = hterm.simple_ident() {
                let var_oid = self.get_or_create_ast_var(
                    link_id,
                    nuc.vari,
                    nuc.rel_vname,
                    vname,
                    &mut tracked,
                )?;
                self.insert_fact_raw(nuc.rel_alva, vec![alt_oid, var_oid], false, false)?;
                if let Some(&slot_id) = slot_ids.get(idx) {
                    self.insert_fact_raw(nuc.rel_varis, vec![slot_id, var_oid], false, false)?;
                }
            }
        }

        for atom in &clause.body {
            let cond_oid = self.create_data_object(nuc.cond)?;
            tracked.push(cond_oid);
            self.insert_fact_raw(nuc.rel_condi, vec![alt_oid, cond_oid], false, false)?;
            if let Some(pred_lid) = self.link_id(&atom.rel_name) {
                self.insert_fact_raw(nuc.rel_pred, vec![cond_oid, pred_lid], false, false)?;
            }
            self.emit_ast_quantifier(cond_oid, atom.quantifier)?;
            for term in &atom.args {
                let (arg_oid, is_var) = self.materialize_ast_term(
                    term,
                    link_id,
                    nuc.vari,
                    nuc.rel_vname,
                    &mut tracked,
                )?;
                if is_var {
                    self.insert_fact_raw(nuc.rel_alva, vec![alt_oid, arg_oid], false, false)?;
                }
                self.insert_fact_raw(nuc.rel_mems, vec![cond_oid, arg_oid], false, false)?;
            }
        }

        self.vr_ast_objects
            .entry(link_id)
            .or_default()
            .extend(tracked);
        Ok(())
    }

    /// Reflexively materializes a `RULE` into Nucleo `RCOND`/`RALT`/`RVAR`/`REF`/`LITER`
    /// objects and `RCONDS`/`RALTS`/`RVARS`/`RARGS`/`RPRED`/`RACTS`/`ROBJ`/`LVAL`/`NEG`/`ONCE`/`REP` facts.
    fn materialize_rule_ast(&mut self, rule_id: ObjectId, ast: &RuleAst) -> AbrialResult<()> {
        let nuc = self.nucleo().clone();
        let mut tracked = Vec::new();

        for atom in &ast.lhs {
            let rcond_oid = self.materialize_rule_atom(rule_id, atom, &mut tracked)?;
            self.insert_fact_raw(nuc.rel_rconds, vec![rule_id, rcond_oid], false, false)?;
        }

        for alt_actions in &ast.alternatives {
            let ralt_oid = self.create_data_object(nuc.ralt)?;
            tracked.push(ralt_oid);
            self.insert_fact_raw(nuc.rel_ralts, vec![rule_id, ralt_oid], false, false)?;
            for act in alt_actions {
                let rcond_oid = self.materialize_rule_atom(rule_id, act, &mut tracked)?;
                self.insert_fact_raw(nuc.rel_racts, vec![ralt_oid, rcond_oid], false, false)?;
            }
        }

        self.rule_ast_objects
            .entry(rule_id)
            .or_default()
            .extend(tracked);
        Ok(())
    }

    fn materialize_rule_atom(
        &mut self,
        rule_id: ObjectId,
        atom: &CondAtomAst,
        tracked: &mut Vec<ObjectId>,
    ) -> AbrialResult<ObjectId> {
        let nuc = self.nucleo().clone();
        let rcond_oid = self.create_data_object(nuc.rcond)?;
        tracked.push(rcond_oid);
        if let Some(pred_lid) = self.link_id(&atom.rel_name) {
            self.insert_fact_raw(nuc.rel_rpred, vec![rcond_oid, pred_lid], false, false)?;
        }
        self.emit_ast_quantifier(rcond_oid, atom.quantifier)?;
        for term in &atom.args {
            let (arg_oid, _) =
                self.materialize_ast_term(term, rule_id, nuc.rvar, nuc.rel_rvars, tracked)?;
            self.insert_fact_raw(nuc.rel_rargs, vec![rcond_oid, arg_oid], false, false)?;
        }
        Ok(rcond_oid)
    }

    fn cleanup_tracked_objects(&mut self, ids: Vec<ObjectId>) -> AbrialResult<()> {
        let mut visited = HashSet::new();
        for oid in ids {
            if self.objects.contains_key(&oid) && !visited.contains(&oid) {
                self.delete_object_visited(oid, &mut visited)?;
            }
        }
        Ok(())
    }

    // -------------------------------------------------------------------------
    // Object Management (Global, Local GENLK, Structural DATA, Scalar VALUE)
    // -------------------------------------------------------------------------

    /// Looks up a named object in `class_id` (or any of its `ISA` subclasses, including
    /// subclasses of both `SUPER` and concrete `ITEM` classes).
    pub fn find_item(&self, class_id: ObjectId, name: &str) -> Option<ObjectId> {
        let key_name = name.to_string();
        if let Some(&id) = self.global_dict.get(&(class_id, key_name.clone())) {
            return Some(id);
        }
        // Check `global_dict` FIRST (O(log N) lookup with 0 BFS allocations on misses)
        // and only test `is_subclass_of` for classes that actually contain an item with `name`.
        for (&cid, _) in &self.classes {
            if cid != class_id {
                if let Some(&id) = self.global_dict.get(&(cid, key_name.clone())) {
                    if self.is_subclass_of(cid, class_id) {
                        return Some(id);
                    }
                }
            }
        }
        None
    }

    /// Returns all object IDs belonging to `class_id` (and optionally its `ISA` subclasses),
    /// sorted deterministically by `ObjectId`.
    pub fn objects_of_class(
        &self,
        class_id: ObjectId,
        include_subclasses: bool,
    ) -> AbrialResult<Vec<ObjectId>> {
        if !self.classes.contains_key(&class_id) {
            return Err(AbrialError::Schema(format!("unknown class {class_id}")));
        }
        let mut out: Vec<ObjectId> = self
            .objects
            .values()
            .filter(|o| {
                if include_subclasses {
                    self.is_subclass_of(o.class_id, class_id)
                } else {
                    o.class_id == class_id
                }
            })
            .map(|o| o.id)
            .collect();
        out.sort();
        Ok(out)
    }

    /// Creates or retrieves a named `ITEM` object in `class_id`, enforcing `CATEG` invariants
    /// (`ddl.htm:325-339`, `nucleo.htm:198`): new named entities cannot be instantiated in
    /// abstract `SUPER`, anonymous `DATA`, or scalar `VALUE` classes.
    pub fn get_or_create_item(&mut self, class_id: ObjectId, name: &str) -> AbrialResult<ObjectId> {
        if let Some(existing) = self.find_item(class_id, name) {
            return Ok(existing);
        }
        let cdef = self
            .classes
            .get(&class_id)
            .ok_or_else(|| AbrialError::Schema(format!("unknown class {class_id}")))?;
        if cdef.categ != Categ::Item {
            return Err(AbrialError::Schema(format!(
                "cannot instantiate named ITEM '{}' in {} class '{}'",
                name, cdef.categ, cdef.name
            )));
        }
        let id = self.alloc_obj_id();
        let rec = ObjectRecord {
            id,
            class_id,
            name: Some(name.to_string()),
            parent_scope: None,
            value: None,
            is_nucleo: false,
        };
        self.objects.insert(id, rec);
        self.global_dict.insert((class_id, name.to_string()), id);
        if self.tx_active {
            self.undo_log.push(UndoEntry::RemoveObject { id });
        }
        // Reflexively materialize `NAME(Class, "name", id)` (`nucleo.htm:886`).
        let rel_name = self.nucleo().rel_name;
        let name_str = self.create_value_object(Value::Str(name.to_string()));
        self.insert_fact_raw(rel_name, vec![class_id, name_str, id], false, false)?;
        Ok(id)
    }

    /// Creates or retrieves a local object scoped to `parent_obj` (for `GENLK` local classes).
    pub fn get_or_create_local_item(
        &mut self,
        parent_obj: ObjectId,
        class_id: ObjectId,
        local_name: &str,
    ) -> AbrialResult<ObjectId> {
        if let Some(&id) = self
            .local_dict
            .get(&(parent_obj, class_id, local_name.to_string()))
        {
            return Ok(id);
        }
        let cdef = self
            .classes
            .get(&class_id)
            .ok_or_else(|| AbrialError::Schema(format!("unknown class {class_id}")))?;
        if cdef.categ != Categ::Item {
            return Err(AbrialError::Schema(format!(
                "cannot instantiate local ITEM '{}' in {} class '{}'",
                local_name, cdef.categ, cdef.name
            )));
        }
        let id = self.alloc_obj_id();
        let rec = ObjectRecord {
            id,
            class_id,
            name: Some(local_name.to_string()),
            parent_scope: Some(parent_obj),
            value: None,
            is_nucleo: false,
        };
        self.objects.insert(id, rec);
        self.local_dict
            .insert((parent_obj, class_id, local_name.to_string()), id);
        if self.tx_active {
            self.undo_log.push(UndoEntry::RemoveObject { id });
        }
        Ok(id)
    }

    /// Resolves a compound local path `A\B\C` for target `class_id` via `GENLK` chain (creating intermediates if needed).
    pub fn resolve_or_create_path(
        &mut self,
        path: &[String],
        class_id: ObjectId,
    ) -> AbrialResult<ObjectId> {
        if path.is_empty() {
            return Err(AbrialError::Schema("empty object path".to_string()));
        }
        if path.len() == 1 {
            return self.get_or_create_item(class_id, &path[0]);
        }

        // Walk GENLK parent classes backwards to determine the class of each prefix segment.
        let mut class_chain = vec![class_id];
        let mut curr_cls = class_id;
        let str_cls = self.nucleo().str_cls;
        for _ in 0..(path.len() - 1) {
            let parent_cls = self
                .classes
                .get(&curr_cls)
                .and_then(|c| c.genlk_id)
                .and_then(|lid| self.links.get(&lid))
                .and_then(|ldef| {
                    // Prefer distinct non-STR parent domain; fall back to first non-STR aspect
                    // for self-referential `GENLK` hierarchies (e.g. `Folder\Folder`).
                    ldef.aspects
                        .iter()
                        .find(|a| a.form.domain_class != curr_cls && a.form.domain_class != str_cls)
                        .or_else(|| ldef.aspects.iter().find(|a| a.form.domain_class != str_cls))
                        .map(|a| a.form.domain_class)
                })
                .unwrap_or(self.nucleo().tobj);
            class_chain.push(parent_cls);
            curr_cls = parent_cls;
        }
        class_chain.reverse();

        let mut scope_obj = self.get_or_create_item(class_chain[0], &path[0])?;
        for idx in 1..path.len() {
            let parent_obj = scope_obj;
            let seg_cls = class_chain[idx];
            let local_obj = self.get_or_create_local_item(parent_obj, seg_cls, &path[idx])?;
            self.ensure_genlk_naming_fact(seg_cls, parent_obj, &path[idx], local_obj)?;
            scope_obj = local_obj;
        }
        Ok(scope_obj)
    }

    /// Materializes the 3-ary `GENLK` naming fact `(Parent, "LocalName", LocalObj)` when a local
    /// object is created/resolved via a compound path (`nucleo.htm:646-660`, `class1.AB:11-16`).
    fn ensure_genlk_naming_fact(
        &mut self,
        seg_cls: ObjectId,
        parent_obj: ObjectId,
        local_name: &str,
        local_obj: ObjectId,
    ) -> AbrialResult<()> {
        let Some(genlk_lid) = self.classes.get(&seg_cls).and_then(|c| c.genlk_id) else {
            return Ok(());
        };
        let Some(ldef) = self.links.get(&genlk_lid).cloned() else {
            return Ok(());
        };
        if ldef.ltype != LinkType::Real || ldef.arity() != 3 {
            return Ok(());
        }
        let str_cls = self.nucleo().str_cls;
        let Some(str_idx) = ldef
            .aspects
            .iter()
            .position(|a| a.form.domain_class == str_cls)
        else {
            return Ok(());
        };
        let child_idx = ldef
            .aspects
            .iter()
            .enumerate()
            .rev()
            .find(|&(i, a)| i != str_idx && self.is_subclass_of(seg_cls, a.form.domain_class))
            .map(|(i, _)| i);
        let Some(child_idx) = child_idx else {
            return Ok(());
        };
        let Some(parent_idx) = (0..3).find(|&i| i != str_idx && i != child_idx) else {
            return Ok(());
        };
        let Some(parent_cls) = self.objects.get(&parent_obj).map(|o| o.class_id) else {
            return Ok(());
        };
        if !self.is_subclass_of(parent_cls, ldef.aspects[parent_idx].form.domain_class) {
            return Ok(());
        }
        // Skip if this local object already has its `GENLK` naming fact materialized.
        if !self
            .facts_for_slot_arg(genlk_lid, child_idx, local_obj)
            .is_empty()
        {
            return Ok(());
        }
        let name_val_oid = self.create_value_object(Value::Str(local_name.to_string()));
        let mut args = vec![parent_obj; 3];
        args[parent_idx] = parent_obj;
        args[str_idx] = name_val_oid;
        args[child_idx] = local_obj;
        let _ = self.insert_fact_raw(genlk_lid, args, false, false)?;
        Ok(())
    }

    /// Creates an unnamed structural `DATA` object (`#id`), enforcing `Categ::Data`.
    pub fn create_data_object(&mut self, class_id: ObjectId) -> AbrialResult<ObjectId> {
        let cdef = self
            .classes
            .get(&class_id)
            .ok_or_else(|| AbrialError::Schema(format!("unknown class {class_id}")))?;
        if cdef.categ != Categ::Data {
            return Err(AbrialError::Schema(format!(
                "cannot instantiate anonymous DATA object in {} class '{}'",
                cdef.categ, cdef.name
            )));
        }
        let id = self.alloc_obj_id();
        let rec = ObjectRecord {
            id,
            class_id,
            name: None,
            parent_scope: None,
            value: None,
            is_nucleo: false,
        };
        self.objects.insert(id, rec);
        if self.tx_active {
            self.undo_log.push(UndoEntry::RemoveObject { id });
        }
        Ok(id)
    }

    /// Creates a distinct scalar `Value` object (`INT`, `NUM`, or `STR`).
    /// Each scalar object is distinct so rules can mutate a specific fact's value object in place (`rules.htm:154-158`).
    pub fn create_value_object(&mut self, value: Value) -> ObjectId {
        let class_id = match &value {
            Value::Int(_) => self.nucleo().int,
            Value::Num(_) => self.nucleo().num,
            Value::Str(_) => self.nucleo().str_cls,
        };
        let id = self.alloc_obj_id();
        let rec = ObjectRecord {
            id,
            class_id,
            name: None,
            parent_scope: None,
            value: Some(value),
            is_nucleo: false,
        };
        self.objects.insert(id, rec);
        if self.tx_active {
            self.undo_log.push(UndoEntry::RemoveObject { id });
        }
        id
    }

    /// Removes an unattached temporary `Value` object (0 incident facts) so transient rule
    /// evaluations and in-place UNIQ updates never leak orphaned `Value` objects.
    pub(crate) fn cleanup_orphan_value(&mut self, id: ObjectId) {
        let is_orphan_val = self
            .objects
            .get(&id)
            .is_some_and(|o| !o.is_nucleo && o.value.is_some())
            && self.obj_facts.get(&id).is_none_or(Vec::is_empty);
        if is_orphan_val {
            self.objects.remove(&id);
            self.obj_facts.remove(&id);
        }
    }

    /// Mutates a `Value` object in place, updating `aspect_val_index` and recording undo history.
    pub fn set_object_value(&mut self, id: ObjectId, new_val: Value) -> AbrialResult<Vec<FactId>> {
        self.set_object_value_internal(id, new_val, false)
    }

    fn set_object_value_internal(
        &mut self,
        id: ObjectId,
        new_val: Value,
        allow_auto_reflexive: bool,
    ) -> AbrialResult<Vec<FactId>> {
        let (old_val, old_class_id) = {
            let obj = self
                .objects
                .get(&id)
                .ok_or_else(|| AbrialError::Schema(format!("unknown object {id}")))?;
            if obj.is_nucleo {
                return Err(AbrialError::ImmutableNucleo(format!(
                    "cannot mutate Nucleo object {id}"
                )));
            }
            if obj.value.is_none() {
                return Err(AbrialError::Schema(format!(
                    "cannot set scalar value on non-VALUE object {} (use rename_object for named ITEMs)",
                    self.display_object(id)
                )));
            }
            if !allow_auto_reflexive && self.is_meta_object(id) {
                return Err(AbrialError::Schema(format!(
                    "cannot directly mutate auto-materialized reflexive value {id} (use rename_object or schema API)"
                )));
            }
            (obj.value.clone(), obj.class_id)
        };

        if old_val.as_ref() == Some(&new_val) {
            return Ok(Vec::new());
        }

        let new_class_id = match &new_val {
            Value::Int(_) => self.nucleo().int,
            Value::Num(_) => self.nucleo().num,
            Value::Str(_) => self.nucleo().str_cls,
        };
        let affected: Vec<(FactId, usize)> = self.obj_facts.get(&id).cloned().unwrap_or_default();
        for &(fid, asp_idx) in &affected {
            if let Some(f) = self.facts.get(&fid) {
                if let Some(ldef) = self.links.get(&f.link_id) {
                    if let Some(asp) = ldef.aspects.get(asp_idx) {
                        if !self.is_subclass_of(new_class_id, asp.form.domain_class) {
                            let actual_cls = self
                                .classes
                                .get(&new_class_id)
                                .map(|c| c.name.clone())
                                .unwrap_or_else(|| new_class_id.to_string());
                            return Err(AbrialError::DomainMismatch {
                                link: ldef.name.clone(),
                                aspect: asp.name.clone(),
                                expected: asp.form.domain_name.clone(),
                                actual: actual_cls,
                            });
                        }
                    }
                    // Re-verify composite KEY(...) uniqueness using the smallest index bucket
                    // (`aspect_obj_index` / `aspect_val_index`) instead of scanning all facts of the link.
                    if !f.is_event && !ldef.keys.is_empty() {
                        for key_indices in &ldef.keys {
                            if !key_indices.contains(&asp_idx) {
                                continue;
                            }
                            let mut best_cands: Option<Vec<FactId>> = None;
                            for &ki in key_indices {
                                let bucket = if f.args[ki] == id {
                                    self.facts_for_slot_value_equiv(f.link_id, ki, &new_val)
                                } else if let Some(val) =
                                    self.objects.get(&f.args[ki]).and_then(|o| o.value.as_ref())
                                {
                                    self.facts_for_slot_value_equiv(f.link_id, ki, val)
                                } else {
                                    self.facts_for_slot_arg(f.link_id, ki, f.args[ki])
                                };
                                let replace = match &best_cands {
                                    None => true,
                                    Some(prev) => bucket.len() < prev.len(),
                                };
                                if replace {
                                    best_cands = Some(bucket);
                                    if best_cands.as_ref().is_some_and(Vec::is_empty) {
                                        break;
                                    }
                                }
                            }
                            let candidates = best_cands.unwrap_or_default();
                            for cand_fid in candidates {
                                if cand_fid == fid {
                                    continue;
                                }
                                if let Some(cand) = self.facts.get(&cand_fid) {
                                    let all_match = key_indices.iter().all(|&ki| {
                                        if f.args[ki] == id {
                                            self.objects
                                                .get(&cand.args[ki])
                                                .and_then(|o| o.value.as_ref())
                                                .is_some_and(|v| values_equal(v, &new_val))
                                        } else {
                                            self.objects_equal(cand.args[ki], f.args[ki])
                                        }
                                    });
                                    if all_match {
                                        return Err(AbrialError::KeyViolation {
                                            link: ldef.name.clone(),
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // Remove old entries from aspect_val_index.
        if let Some(ref ov) = old_val {
            for &(fid, asp_idx) in &affected {
                if let Some(f) = self.facts.get(&fid) {
                    if let Some(vec) =
                        self.aspect_val_index
                            .get_mut(&(f.link_id, asp_idx, ov.clone()))
                    {
                        vec.retain(|&x| x != fid);
                    }
                }
            }
        }

        // Update record + class_id if value variant changed (for untyped `SET`).
        if let Some(obj) = self.objects.get_mut(&id) {
            obj.value = Some(new_val.clone());
            obj.class_id = new_class_id;
        }
        if self.tx_active {
            self.undo_log.push(UndoEntry::RestoreObjectValue {
                id,
                old_value: old_val,
                old_class_id,
            });
        }

        // Insert updated entries into aspect_val_index.
        let mut affected_facts = Vec::with_capacity(affected.len());
        for (fid, asp_idx) in affected {
            if let Some(f) = self.facts.get(&fid) {
                self.aspect_val_index
                    .entry((f.link_id, asp_idx, new_val.clone()))
                    .or_default()
                    .push(fid);
                if !affected_facts.contains(&fid) {
                    affected_facts.push(fid);
                }
            }
        }
        // Maintain deterministic numeric/lexicographic SET ordering after value mutation.
        self.resort_incident_set_buckets(id);
        Ok(affected_facts)
    }

    /// Deletes a user object and all facts referencing it, transitively cascading `HOLD`-owned
    /// child objects (`ddl.htm:267-271`) while rejecting immutable Nucleo objects and live schema descriptors.
    pub fn delete_object(&mut self, id: ObjectId) -> AbrialResult<()> {
        if let Some(rec) = self.objects.get(&id) {
            if rec.is_nucleo {
                return Err(AbrialError::ImmutableNucleo(format!(
                    "cannot delete Nucleo object {}",
                    self.display_object(id)
                )));
            }
        }
        let is_meta_obj = self
            .objects
            .get(&id)
            .is_some_and(|rec| self.nucleo().is_meta_class(rec.class_id));
        if self.classes.contains_key(&id)
            || self.links.contains_key(&id)
            || self.rules.contains_key(&id)
            || is_meta_obj
        {
            return Err(AbrialError::Schema(format!(
                "cannot delete live schema/AST descriptor '{}' via delete_object (use delete_class/delete_link/delete_association/delete_rule)",
                self.display_object(id)
            )));
        }
        let mut visited = HashSet::new();
        self.delete_object_visited(id, &mut visited)
    }

    fn delete_object_visited(
        &mut self,
        id: ObjectId,
        visited: &mut HashSet<ObjectId>,
    ) -> AbrialResult<()> {
        if !visited.insert(id) {
            return Ok(());
        }
        let Some(rec) = self.objects.get(&id).cloned() else {
            return Ok(());
        };
        if rec.is_nucleo {
            return Err(AbrialError::ImmutableNucleo(format!(
                "cannot delete Nucleo object {}",
                self.display_object(id)
            )));
        }
        // Collect any owned auto-reflexive scalar value objects (`NAME`/`ANAME`/`VNAME`/`RVARS`/`LVAL`
        // arg 1) so deleting `id` leaves zero orphaned internal STR/AVAL objects behind.
        let nuc = self.nucleo().clone();
        let mut owned_meta_vals: Vec<ObjectId> = Vec::new();
        let incident: Vec<FactId> = self
            .obj_facts
            .get(&id)
            .map(|v| v.iter().map(|(fid, _)| *fid).collect())
            .unwrap_or_default();
        for &fid in &incident {
            if let Some(f) = self.facts.get(&fid) {
                let is_owned_name = (f.link_id == nuc.rel_name
                    || f.link_id == nuc.rel_aname
                    || f.link_id == nuc.rel_vname
                    || f.link_id == nuc.rel_rvars)
                    && f.args.len() == 3
                    && f.args[2] == id;
                let is_owned_lval =
                    f.link_id == nuc.rel_lval && f.args.len() == 2 && f.args[0] == id;
                if is_owned_name || is_owned_lval {
                    owned_meta_vals.push(f.args[1]);
                }
            }
        }
        // Retract all incident facts, cascading deletion to `HOLD`-owned dependent objects.
        for fid in incident {
            if self.facts.contains_key(&fid) {
                self.retract_fact_internal_visited(fid, true, visited)?;
            }
        }
        for val_oid in owned_meta_vals {
            if !visited.contains(&val_oid)
                && self.objects.get(&val_oid).is_some_and(|o| !o.is_nucleo)
                && self
                    .obj_facts
                    .get(&val_oid)
                    .map(|v| v.is_empty())
                    .unwrap_or(true)
            {
                self.delete_object_visited(val_oid, visited)?;
            }
        }
        // Also delete any local `GENLK` child objects scoped directly under `id`.
        let local_children: Vec<ObjectId> = self
            .local_dict
            .iter()
            .filter_map(
                |(&(parent, _, _), &child_id)| {
                    if parent == id {
                        Some(child_id)
                    } else {
                        None
                    }
                },
            )
            .collect();
        for child_id in local_children {
            if !visited.contains(&child_id) && self.objects.contains_key(&child_id) {
                self.delete_object_visited(child_id, visited)?;
            }
        }
        if self.objects.contains_key(&id) {
            self.remove_object_raw(id);
            if self.tx_active {
                self.undo_log.push(UndoEntry::RestoreObject { record: rec });
            }
        }
        Ok(())
    }

    /// Renames a user named `ITEM` object (`RENAME` / `_TEXT` entity branch, `abrisref.htm:5826-5869`),
    /// updating global/local dictionaries, `GENLK` naming fact values, `SET`-aspect sort order, and `UndoLog`.
    pub fn rename_object(&mut self, id: ObjectId, new_name: &str) -> AbrialResult<()> {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return Err(AbrialError::Schema(
                "new object name cannot be empty".to_string(),
            ));
        }
        let rec = self
            .objects
            .get(&id)
            .cloned()
            .ok_or_else(|| AbrialError::Schema(format!("unknown object {id}")))?;
        if rec.is_nucleo {
            return Err(AbrialError::ImmutableNucleo(format!(
                "cannot rename Nucleo object {}",
                self.display_object(id)
            )));
        }
        if self.nucleo().is_meta_class(rec.class_id) {
            return Err(AbrialError::Schema(format!(
                "cannot rename schema/AST descriptor '{}' via rename_object",
                self.display_object(id)
            )));
        }
        let Some(old_name) = rec.name.clone() else {
            return Err(AbrialError::Schema(format!(
                "cannot rename unnamed DATA/VALUE object {id}"
            )));
        };
        if old_name == trimmed {
            return Ok(());
        }

        // Reject duplicate name within the same scope & class.
        if let Some(parent) = rec.parent_scope {
            if self
                .local_dict
                .contains_key(&(parent, rec.class_id, trimmed.to_string()))
            {
                return Err(AbrialError::Schema(format!(
                    "local object '{trimmed}' already exists in this scope"
                )));
            }
        } else if self
            .global_dict
            .contains_key(&(rec.class_id, trimmed.to_string()))
        {
            return Err(AbrialError::Schema(format!(
                "object '{trimmed}' already exists in class"
            )));
        }

        // Collect reflexive naming value object(s) to sync alongside the rename so we can
        // update them safely and revert `apply_rename_raw` cleanly if a KEY/domain constraint fails.
        let mut naming_val_oids: Vec<ObjectId> = Vec::new();
        if rec.parent_scope.is_some() {
            if let Some(genlk_lid) = self.classes.get(&rec.class_id).and_then(|c| c.genlk_id) {
                let str_cls = self.nucleo().str_cls;
                if let Some(ldef) = self.links.get(&genlk_lid).cloned() {
                    if ldef.arity() == 3 {
                        if let Some(str_idx) = ldef
                            .aspects
                            .iter()
                            .position(|a| a.form.domain_class == str_cls)
                        {
                            let incident: Vec<FactId> = self
                                .obj_facts
                                .get(&id)
                                .map(|v| {
                                    v.iter()
                                        .filter_map(|&(fid, _)| {
                                            self.facts
                                                .get(&fid)
                                                .filter(|f| f.link_id == genlk_lid)
                                                .map(|_| fid)
                                        })
                                        .collect()
                                })
                                .unwrap_or_default();
                            for fid in incident {
                                if let Some(val_oid) = self
                                    .facts
                                    .get(&fid)
                                    .and_then(|f| f.args.get(str_idx))
                                    .copied()
                                {
                                    naming_val_oids.push(val_oid);
                                }
                            }
                        }
                    }
                }
            }
        } else {
            let rel_name = self.nucleo().rel_name;
            let name_fids = self.facts_for_slot_arg(rel_name, 2, id);
            for fid in name_fids {
                if let Some(val_oid) = self.facts.get(&fid).and_then(|f| f.args.get(1)).copied() {
                    naming_val_oids.push(val_oid);
                }
            }
        }

        // Update naming value objects first (reverting already-updated ones on failure) before mutating dicts.
        let mut updated_vals: Vec<(ObjectId, Value)> = Vec::new();
        for val_oid in naming_val_oids {
            let prev = self.objects.get(&val_oid).and_then(|o| o.value.clone());
            if let Err(e) =
                self.set_object_value_internal(val_oid, Value::Str(trimmed.to_string()), true)
            {
                for (uoid, uval) in updated_vals.into_iter().rev() {
                    let _ = self.set_object_value_internal(uoid, uval, true);
                }
                return Err(e);
            }
            if let Some(pv) = prev {
                updated_vals.push((val_oid, pv));
            }
        }

        self.apply_rename_raw(id, &old_name, trimmed);
        if self.tx_active {
            self.undo_log.push(UndoEntry::RenameObject { id, old_name });
        }

        // Re-sort any `SET` aspect buckets that contain facts referencing `id`.
        self.resort_incident_set_buckets(id);
        Ok(())
    }

    fn apply_rename_raw(&mut self, id: ObjectId, old_name: &str, new_name: &str) {
        if let Some(rec) = self.objects.get_mut(&id) {
            let cls = rec.class_id;
            let parent = rec.parent_scope;
            rec.name = Some(new_name.to_string());
            if let Some(p) = parent {
                self.local_dict.remove(&(p, cls, old_name.to_string()));
                self.local_dict.insert((p, cls, new_name.to_string()), id);
            } else {
                self.global_dict.remove(&(cls, old_name.to_string()));
                self.global_dict.insert((cls, new_name.to_string()), id);
            }
        }
    }

    fn resort_incident_set_buckets(&mut self, id: ObjectId) {
        let mut buckets: HashSet<(ObjectId, usize, ObjectId)> = HashSet::new();
        if let Some(inc) = self.obj_facts.get(&id) {
            for &(fid, _) in inc {
                if let Some(f) = self.facts.get(&fid) {
                    if let Some(ldef) = self.links.get(&f.link_id) {
                        for (aidx, (&arg_id, asp)) in
                            f.args.iter().zip(ldef.aspects.iter()).enumerate()
                        {
                            if asp.form.aspect_type == AspectType::Set {
                                buckets.insert((f.link_id, aidx, arg_id));
                            }
                        }
                    }
                }
            }
        }
        for key in buckets {
            if let Some(fids) = self.aspect_obj_index.get(&key).cloned() {
                let mut keyed: Vec<(Vec<SortKeyAtom>, FactId)> = fids
                    .into_iter()
                    .map(|fid| (self.fact_sort_key(fid), fid))
                    .collect();
                keyed.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
                let sorted: Vec<FactId> = keyed.into_iter().map(|(_, fid)| fid).collect();
                self.aspect_obj_index.insert(key, sorted);
            }
        }
    }

    /// Toggles a unary `REAL` aspect on `obj_id` (`_SWAP`, `abrisref.htm:7526-7578`):
    /// retracts the unary fact if present (returning `false`), or asserts it if absent (`true`).
    pub fn toggle_unary_fact(&mut self, link_id: ObjectId, obj_id: ObjectId) -> AbrialResult<bool> {
        let ldef = self
            .links
            .get(&link_id)
            .ok_or_else(|| AbrialError::Schema(format!("unknown relation {link_id}")))?
            .clone();
        if ldef.is_nucleo {
            return Err(AbrialError::ImmutableNucleo(format!(
                "cannot toggle Nucleo relation '{}'",
                ldef.name
            )));
        }
        if ldef.ltype != LinkType::Real || ldef.arity() != 1 {
            return Err(AbrialError::Schema(format!(
                "toggle_unary_fact requires a 1-ary REAL link, got '{}' (ltype={:?}, arity={})",
                ldef.name,
                ldef.ltype,
                ldef.arity()
            )));
        }
        if let Some(fid) = self.find_matching_fact(link_id, &[obj_id]) {
            self.retract_fact(fid)?;
            Ok(false)
        } else {
            self.assert_fact(link_id, vec![obj_id])?;
            Ok(true)
        }
    }

    /// Deletes a user production rule (`RULE`), its descriptor object, and predicate index entries.
    pub fn delete_rule(&mut self, rule_name: &str) -> AbrialResult<()> {
        let rid = self
            .rule_by_name
            .get(rule_name)
            .copied()
            .ok_or_else(|| AbrialError::Schema(format!("unknown rule '{rule_name}'")))?;
        if self.rules.get(&rid).is_some_and(|r| r.is_nucleo) {
            return Err(AbrialError::ImmutableNucleo(format!(
                "cannot delete Nucleo rule '{rule_name}'"
            )));
        }
        self.rules.remove(&rid);
        self.rule_by_name.remove(rule_name);
        for list in self.rules_by_predicate.values_mut() {
            list.retain(|&x| x != rid);
        }
        for list in self.neg_rules_by_predicate.values_mut() {
            list.retain(|&x| x != rid);
        }
        if let Some(ast_objs) = self.rule_ast_objects.remove(&rid) {
            self.cleanup_tracked_objects(ast_objs)?;
        }
        let mut visited = HashSet::new();
        self.delete_object_visited(rid, &mut visited)?;
        Ok(())
    }

    /// Removes all virtual association (`VR`) clauses from a user link and restores `LTYPE` to `REAL`.
    pub fn delete_association(&mut self, link_name: &str) -> AbrialResult<()> {
        let lid = self
            .link_id(link_name)
            .ok_or_else(|| AbrialError::Schema(format!("unknown link '{link_name}'")))?;
        if self.links[&lid].is_nucleo {
            return Err(AbrialError::ImmutableNucleo(format!(
                "cannot delete Nucleo association '{link_name}'"
            )));
        }
        if self.associations.remove(&lid).is_none() {
            return Err(AbrialError::Schema(format!(
                "link '{link_name}' has no virtual association clauses"
            )));
        }
        if let Some(ast_objs) = self.vr_ast_objects.remove(&lid) {
            self.cleanup_tracked_objects(ast_objs)?;
        }
        if let Some(ldef) = self.links.get_mut(&lid) {
            ldef.ltype = LinkType::Real;
        }
        // Sync reflexive `LTYPE(link, REAL)`.
        let rel_ltype = self.nucleo().rel_ltype;
        let old: Vec<FactId> = self
            .aspect_obj_index
            .get(&(rel_ltype, 0, lid))
            .cloned()
            .unwrap_or_default();
        for fid in old {
            self.retract_fact_internal(fid, false)?;
        }
        let real_obj = self.nucleo().ltype_real;
        self.insert_fact_raw(rel_ltype, vec![lid, real_obj], false, false)?;
        Ok(())
    }

    /// Deletes a user `LINK`, all of its facts, `SLOT` descriptors, VR clauses, and rule index entries.
    pub fn delete_link(&mut self, link_name: &str) -> AbrialResult<()> {
        let lid = self
            .link_id(link_name)
            .ok_or_else(|| AbrialError::Schema(format!("unknown link '{link_name}'")))?;
        let ldef = self.links[&lid].clone();
        if ldef.is_nucleo {
            return Err(AbrialError::ImmutableNucleo(format!(
                "cannot delete Nucleo link '{link_name}'"
            )));
        }
        // Reject if referenced as `GENLK` by any class.
        for cdef in self.classes.values() {
            if cdef.genlk_id == Some(lid) {
                return Err(AbrialError::Schema(format!(
                    "cannot delete link '{link_name}' while class '{}' uses it as GENLK",
                    cdef.name
                )));
            }
        }
        // Retract all facts belonging to this link.
        let fids = self.facts_of_link(lid);
        for fid in fids {
            self.retract_fact_internal(fid, true)?;
        }
        self.associations.remove(&lid);
        if let Some(ast_objs) = self.vr_ast_objects.remove(&lid) {
            self.cleanup_tracked_objects(ast_objs)?;
        }
        if let Some(key_objs) = self.link_key_objects.remove(&lid) {
            self.cleanup_tracked_objects(key_objs)?;
        }
        self.rules_by_predicate.remove(&lid);
        self.neg_rules_by_predicate.remove(&lid);
        self.facts_by_link.remove(&lid);
        // Remove link descriptor & registry entries before deleting descriptor objects.
        self.links.remove(&lid);
        self.link_by_name.remove(link_name);
        // Delete SLOT descriptors and their reflexive facts.
        let mut visited = HashSet::new();
        for asp in &ldef.aspects {
            self.delete_object_visited(asp.id, &mut visited)?;
        }
        self.delete_object_visited(lid, &mut visited)?;
        Ok(())
    }

    /// Removes a user `ISA(sub_cls, super_cls)` inheritance edge and its reflexive fact.
    pub fn remove_isa(&mut self, sub_cls: ObjectId, super_cls: ObjectId) -> AbrialResult<()> {
        let sub = self
            .classes
            .get(&sub_cls)
            .ok_or_else(|| AbrialError::Schema(format!("unknown class {sub_cls}")))?;
        if sub.is_nucleo {
            return Err(AbrialError::ImmutableNucleo(format!(
                "cannot modify ISA on Nucleo class '{}'",
                sub.name
            )));
        }
        if let Some(cdef) = self.classes.get_mut(&sub_cls) {
            let before = cdef.parents.len();
            cdef.parents.retain(|&p| p != super_cls);
            if cdef.parents.len() == before {
                return Err(AbrialError::Schema(
                    "specified ISA relationship does not exist".to_string(),
                ));
            }
        }
        let rel_isa = self.nucleo().rel_isa;
        if let Some(fid) = self.find_matching_fact(rel_isa, &[sub_cls, super_cls]) {
            self.retract_fact_internal(fid, false)?;
        }
        Ok(())
    }

    /// Deletes a user `CLASS` (rejecting Nucleo classes, classes with subclasses, or classes
    /// still referenced as domains by existing links), cascading deletion to its member objects.
    pub fn delete_class(&mut self, class_name: &str) -> AbrialResult<()> {
        let cid = self
            .class_id(class_name)
            .ok_or_else(|| AbrialError::Schema(format!("unknown class '{class_name}'")))?;
        if self.classes[&cid].is_nucleo {
            return Err(AbrialError::ImmutableNucleo(format!(
                "cannot delete Nucleo class '{class_name}'"
            )));
        }
        for cdef in self.classes.values() {
            if cdef.id != cid && cdef.parents.contains(&cid) {
                return Err(AbrialError::Schema(format!(
                    "cannot delete class '{class_name}' while subclass '{}' inherits from it",
                    cdef.name
                )));
            }
        }
        for ldef in self.links.values() {
            if !ldef.is_nucleo && ldef.ltype != LinkType::Event {
                if let Some(asp) = ldef.aspects.iter().find(|a| a.form.domain_class == cid) {
                    return Err(AbrialError::Schema(format!(
                        "cannot delete class '{class_name}' while link '{}.{}' references it",
                        ldef.name, asp.name
                    )));
                }
            }
        }
        // Delete all direct member objects of this class first.
        let members = self.objects_of_class(cid, false)?;
        for oid in members {
            if oid != cid && self.objects.contains_key(&oid) {
                self.delete_object(oid)?;
            }
        }
        self.classes.remove(&cid);
        self.class_by_name.remove(class_name);
        let mut visited = HashSet::new();
        self.delete_object_visited(cid, &mut visited)?;
        Ok(())
    }

    fn remove_object_raw(&mut self, id: ObjectId) {
        if let Some(rec) = self.objects.remove(&id) {
            if let Some(name) = rec.name {
                if let Some(parent) = rec.parent_scope {
                    self.local_dict.remove(&(parent, rec.class_id, name));
                } else {
                    self.global_dict.remove(&(rec.class_id, name));
                }
            }
            self.obj_facts.remove(&id);
        }
    }

    fn restore_object_raw(&mut self, rec: ObjectRecord) {
        let id = rec.id;
        if let Some(ref name) = rec.name {
            if let Some(parent) = rec.parent_scope {
                self.local_dict
                    .insert((parent, rec.class_id, name.clone()), id);
            } else {
                self.global_dict.insert((rec.class_id, name.clone()), id);
            }
        }
        self.objects.insert(id, rec);
    }

    /// Formats an object for human-readable display (respecting local `GENLK` paths and values).
    pub fn display_object(&self, id: ObjectId) -> String {
        let Some(rec) = self.objects.get(&id) else {
            return format!("{id}");
        };
        if let Some(ref val) = rec.value {
            return val.format_ddl();
        }
        if let Some(ref name) = rec.name {
            if let Some(parent) = rec.parent_scope {
                return format!("{}\\{name}", self.display_object(parent));
            }
            return name.clone();
        }
        format!("#{}", id.get())
    }

    /// Semantic equality of two object IDs: compares scalar `Value`s by content and entities by `ObjectId`.
    pub fn objects_equal(&self, a: ObjectId, b: ObjectId) -> bool {
        if a == b {
            return true;
        }
        match (
            self.objects.get(&a).and_then(|o| o.value.as_ref()),
            self.objects.get(&b).and_then(|o| o.value.as_ref()),
        ) {
            (Some(va), Some(vb)) => va == vb,
            _ => false,
        }
    }

    // -------------------------------------------------------------------------
    // Fact Assertion, Symmetric Indexing, UNIQ/KEY/HOLD Constraints & MOVE
    // -------------------------------------------------------------------------

    /// Asserts a ground n-ary fact directly (without triggering rules; use `assert_fact_tx` for active rules).
    pub fn assert_fact(&mut self, link_id: ObjectId, args: Vec<ObjectId>) -> AbrialResult<FactId> {
        self.insert_fact_raw(link_id, args, false, false)
    }

    /// Asserts a transient transactional event fact (automatically retracted when root transaction commits).
    pub fn assert_event(&mut self, link_id: ObjectId, args: Vec<ObjectId>) -> AbrialResult<FactId> {
        let fid = self.insert_fact_raw(link_id, args, false, true)?;
        self.active_events.push(fid);
        Ok(fid)
    }

    pub(crate) fn insert_fact_raw(
        &mut self,
        link_id: ObjectId,
        args: Vec<ObjectId>,
        is_nucleo: bool,
        is_event: bool,
    ) -> AbrialResult<FactId> {
        let ldef = self
            .links
            .get(&link_id)
            .ok_or_else(|| AbrialError::Schema(format!("unknown relation {link_id}")))?
            .clone();

        if !is_nucleo && matches!(ldef.ltype, LinkType::Virt | LinkType::Prim) {
            return Err(AbrialError::Schema(format!(
                "cannot assert ground fact into {:?} relation '{}'",
                ldef.ltype, ldef.name
            )));
        }

        if args.len() != ldef.arity() {
            return Err(AbrialError::ArityMismatch {
                relation: ldef.name.clone(),
                expected: ldef.arity(),
                actual: args.len(),
            });
        }

        // Domain validation with ISA inheritance.
        for (idx, (&arg_id, asp)) in args.iter().zip(ldef.aspects.iter()).enumerate() {
            let arg_rec = self.objects.get(&arg_id).ok_or_else(|| {
                AbrialError::Schema(format!(
                    "unknown object {arg_id} for '{}.{}' (pos {idx})",
                    ldef.name, asp.name
                ))
            })?;
            if !self.is_subclass_of(arg_rec.class_id, asp.form.domain_class) {
                let actual_cls = self
                    .classes
                    .get(&arg_rec.class_id)
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| arg_rec.class_id.to_string());
                return Err(AbrialError::DomainMismatch {
                    link: ldef.name.clone(),
                    aspect: asp.name.clone(),
                    expected: asp.form.domain_name.clone(),
                    actual: actual_cls,
                });
            }
        }

        // Idempotent deduplication for identical non-event tuples (comparing Values semantically).
        if !is_event {
            if let Some(existing_fid) = self.find_matching_fact(link_id, &args) {
                return Ok(existing_fid);
            }
        }

        // Enforce UNIQ aspect cardinality (`ddl.htm:153-276`):
        // an object in a `Uniq` slot may appear in at most one fact of this relation at that slot.
        if !is_event {
            for (idx, (&arg_id, asp)) in args.iter().zip(ldef.aspects.iter()).enumerate() {
                if asp.form.aspect_type == AspectType::Uniq {
                    let is_value_obj = self
                        .objects
                        .get(&arg_id)
                        .and_then(|o| o.value.as_ref())
                        .is_some();
                    if !is_value_obj {
                        if let Some(existing) = self.aspect_obj_index.get(&(link_id, idx, arg_id)) {
                            if !existing.is_empty() {
                                return Err(AbrialError::UniqViolation {
                                    link: ldef.name.clone(),
                                    aspect: asp.name.clone(),
                                    object: self.display_object(arg_id),
                                });
                            }
                        }
                    }
                }
            }

            // Enforce composite KEY(...) uniqueness (`ddl.htm:304-324`).
            for key_indices in &ldef.keys {
                if let Some(first_idx) = key_indices.first().copied() {
                    let candidates = self.facts_for_slot_arg(link_id, first_idx, args[first_idx]);
                    for cand_fid in candidates {
                        if let Some(cand) = self.facts.get(&cand_fid) {
                            let all_match = key_indices
                                .iter()
                                .all(|&ki| self.objects_equal(cand.args[ki], args[ki]));
                            if all_match {
                                return Err(AbrialError::KeyViolation {
                                    link: ldef.name.clone(),
                                });
                            }
                        }
                    }
                }
            }
        }

        let fid = self.alloc_fact_id();
        let record = FactRecord {
            id: fid,
            link_id,
            args: args.clone(),
            is_nucleo,
            is_event,
        };
        self.index_fact_insert(record, &ldef, None);

        if self.tx_active {
            self.undo_log.push(UndoEntry::RemoveFact { id: fid });
        }
        Ok(fid)
    }

    fn index_fact_insert(
        &mut self,
        record: FactRecord,
        ldef: &LinkDef,
        restore_positions: Option<&[usize]>,
    ) {
        let fid = record.id;
        let link_id = record.link_id;
        let args = record.args.clone();
        self.facts.insert(fid, record);
        self.facts_by_link.entry(link_id).or_default().push(fid);

        for (idx, (&arg_id, asp)) in args.iter().zip(ldef.aspects.iter()).enumerate() {
            if let Some(positions) = restore_positions {
                let bucket = self
                    .aspect_obj_index
                    .entry((link_id, idx, arg_id))
                    .or_default();
                let pos = positions[idx].min(bucket.len());
                bucket.insert(pos, fid);
            } else if asp.form.aspect_type == AspectType::Set {
                // Maintain deterministic sorted order for SET aspects (`ddl.htm:478-481`).
                let key_new = self.fact_sort_key(fid);
                let insert_at = self
                    .aspect_obj_index
                    .get(&(link_id, idx, arg_id))
                    .map(|existing| {
                        existing
                            .iter()
                            .position(|&existing_fid| self.fact_sort_key(existing_fid) > key_new)
                            .unwrap_or(existing.len())
                    })
                    .unwrap_or(0);
                self.aspect_obj_index
                    .entry((link_id, idx, arg_id))
                    .or_default()
                    .insert(insert_at, fid);
            } else {
                self.aspect_obj_index
                    .entry((link_id, idx, arg_id))
                    .or_default()
                    .push(fid);
            }

            if let Some(val) = self.objects.get(&arg_id).and_then(|o| o.value.clone()) {
                self.aspect_val_index
                    .entry((link_id, idx, val))
                    .or_default()
                    .push(fid);
            }
            self.obj_facts.entry(arg_id).or_default().push((fid, idx));
        }
    }

    fn fact_sort_key(&self, fid: FactId) -> Vec<SortKeyAtom> {
        self.facts
            .get(&fid)
            .map(|f| {
                f.args
                    .iter()
                    .map(
                        |&oid| match self.objects.get(&oid).and_then(|o| o.value.as_ref()) {
                            Some(Value::Int(i)) => SortKeyAtom::Int(*i),
                            Some(Value::Num(n)) => SortKeyAtom::Num(*n),
                            Some(Value::Str(s)) => SortKeyAtom::Text(s.clone()),
                            None => SortKeyAtom::Text(self.display_object(oid)),
                        },
                    )
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Finds an existing fact matching `link_id` and all `args` (with semantic `Value` comparison).
    pub fn find_matching_fact(&self, link_id: ObjectId, args: &[ObjectId]) -> Option<FactId> {
        if args.is_empty() {
            return None;
        }
        let candidates = self.facts_for_slot_arg(link_id, 0, args[0]);
        for fid in candidates {
            if let Some(f) = self.facts.get(&fid) {
                if f.args.len() == args.len()
                    && f.args
                        .iter()
                        .zip(args.iter())
                        .all(|(&a, &b)| self.objects_equal(a, b))
                {
                    return Some(fid);
                }
            }
        }
        None
    }

    /// O(1) symmetric aspect lookup: returns all `FactId`s matching `(link_id, aspect_idx, arg)`.
    /// If `arg` is a `Value` object, searches via `aspect_val_index` so value literals match semantically.
    pub fn facts_for_slot_arg(
        &self,
        link_id: ObjectId,
        aspect_idx: usize,
        arg_id: ObjectId,
    ) -> Vec<FactId> {
        if let Some(val) = self.objects.get(&arg_id).and_then(|o| o.value.as_ref()) {
            return self
                .aspect_val_index
                .get(&(link_id, aspect_idx, val.clone()))
                .cloned()
                .unwrap_or_default();
        }
        self.aspect_obj_index
            .get(&(link_id, aspect_idx, arg_id))
            .cloned()
            .unwrap_or_default()
    }

    /// O(1) symmetric lookup by literal scalar `Value`.
    pub fn facts_for_slot_value(
        &self,
        link_id: ObjectId,
        aspect_idx: usize,
        val: &Value,
    ) -> Vec<FactId> {
        self.aspect_val_index
            .get(&(link_id, aspect_idx, val.clone()))
            .cloned()
            .unwrap_or_default()
    }

    /// O(1) symmetric value lookup covering `Int(k) <-> Num(k.0)` numeric equivalence.
    pub(crate) fn facts_for_slot_value_equiv(
        &self,
        link_id: ObjectId,
        aspect_idx: usize,
        val: &Value,
    ) -> Vec<FactId> {
        let mut list = self.facts_for_slot_value(link_id, aspect_idx, val);
        let alt = match val {
            Value::Int(i) => Some(Value::num(*i as f64)),
            Value::Num(n)
                if n.is_finite()
                    && (n - n.trunc()).abs() < 1e-12
                    && *n >= (i64::MIN as f64)
                    && *n <= (i64::MAX as f64) =>
            {
                Some(Value::Int(n.trunc() as i64))
            }
            _ => None,
        };
        if let Some(av) = alt {
            for fid in self.facts_for_slot_value(link_id, aspect_idx, &av) {
                if !list.contains(&fid) {
                    list.push(fid);
                }
            }
        }
        list
    }

    /// Returns all materialized facts of a relation `link_id`.
    pub fn facts_of_link(&self, link_id: ObjectId) -> Vec<FactId> {
        self.facts_by_link
            .get(&link_id)
            .cloned()
            .unwrap_or_default()
    }

    /// Retracts a fact, enforcing `Nucleo` immutability and cascading `HOLD` aspect ownership (`ddl.htm:267-271`).
    pub fn retract_fact(&mut self, fid: FactId) -> AbrialResult<()> {
        self.retract_fact_internal(fid, true)
    }

    /// Deletes all non-holding facts on an object's aspect (`_DELA`), rejecting holding aspects (`abrisref.htm:6932`).
    pub fn delete_aspect_links(
        &mut self,
        obj_id: ObjectId,
        link_id: ObjectId,
        aspect_idx: usize,
    ) -> AbrialResult<usize> {
        let ldef = self
            .links
            .get(&link_id)
            .ok_or_else(|| AbrialError::Schema(format!("unknown relation {link_id}")))?
            .clone();
        if ldef.is_nucleo {
            return Err(AbrialError::ImmutableNucleo(format!(
                "cannot clear Nucleo relation '{}'",
                ldef.name
            )));
        }
        let asp = ldef.aspects.get(aspect_idx).ok_or_else(|| {
            AbrialError::Schema(format!(
                "invalid aspect index {aspect_idx} on {}",
                ldef.name
            ))
        })?;
        if asp.form.hold {
            return Err(AbrialError::HoldingAspectProtected {
                link: ldef.name,
                aspect: asp.name.clone(),
            });
        }
        let fids = self.facts_for_slot_arg(link_id, aspect_idx, obj_id);
        let count = fids.len();
        for fid in fids {
            self.retract_fact_internal(fid, true)?;
        }
        Ok(count)
    }

    pub(crate) fn retract_fact_internal(
        &mut self,
        fid: FactId,
        cascade_hold: bool,
    ) -> AbrialResult<()> {
        let mut visited = HashSet::new();
        self.retract_fact_internal_visited(fid, cascade_hold, &mut visited)
    }

    fn retract_fact_internal_visited(
        &mut self,
        fid: FactId,
        cascade_hold: bool,
        visited: &mut HashSet<ObjectId>,
    ) -> AbrialResult<()> {
        let Some(rec) = self.facts.get(&fid).cloned() else {
            return Ok(());
        };
        if rec.is_nucleo {
            return Err(AbrialError::ImmutableNucleo(format!(
                "cannot retract Nucleo fact {fid}"
            )));
        }

        let ldef = self.links[&rec.link_id].clone();
        let mut aspect_positions = Vec::with_capacity(rec.args.len());
        let mut owned_to_cascade = Vec::new();

        self.facts.remove(&fid);
        if let Some(list) = self.facts_by_link.get_mut(&rec.link_id) {
            list.retain(|&x| x != fid);
        }

        for (idx, (&arg_id, asp)) in rec.args.iter().zip(ldef.aspects.iter()).enumerate() {
            let mut empty_obj_bucket = false;
            let pos = self
                .aspect_obj_index
                .get_mut(&(rec.link_id, idx, arg_id))
                .and_then(|bucket| {
                    let p = bucket.iter().position(|&x| x == fid)?;
                    bucket.remove(p);
                    empty_obj_bucket = bucket.is_empty();
                    Some(p)
                })
                .unwrap_or(0);
            if empty_obj_bucket {
                self.aspect_obj_index.remove(&(rec.link_id, idx, arg_id));
            }
            aspect_positions.push(pos);

            if let Some(val) = self.objects.get(&arg_id).and_then(|o| o.value.clone()) {
                let mut empty_val_bucket = false;
                if let Some(vbucket) =
                    self.aspect_val_index
                        .get_mut(&(rec.link_id, idx, val.clone()))
                {
                    vbucket.retain(|&x| x != fid);
                    empty_val_bucket = vbucket.is_empty();
                }
                if empty_val_bucket {
                    self.aspect_val_index.remove(&(rec.link_id, idx, val));
                }
            }
            let mut empty_of = false;
            if let Some(of) = self.obj_facts.get_mut(&arg_id) {
                of.retain(|&(f, a)| !(f == fid && a == idx));
                empty_of = of.is_empty();
            }
            if empty_of {
                self.obj_facts.remove(&arg_id);
            }

            if cascade_hold
                && asp.form.hold
                && !self.objects.get(&arg_id).is_some_and(|o| o.is_nucleo)
            {
                owned_to_cascade.push(arg_id);
            }
        }

        if let Some(prev_prov) = self.fact_provenance.remove(&fid) {
            if self.tx_active {
                self.undo_log.push(UndoEntry::RestoreFactProvenance {
                    id: fid,
                    prev: Some(prev_prov),
                });
            }
        }
        if let Some(prev_temp) = self.fact_temporal.remove(&fid) {
            if self.tx_active {
                self.undo_log.push(UndoEntry::RestoreFactTemporal {
                    id: fid,
                    prev: Some(prev_temp),
                });
            }
        }
        if let Some(prev_conf) = self.fact_confidence.remove(&fid) {
            if self.tx_active {
                self.undo_log.push(UndoEntry::RestoreFactConfidence {
                    id: fid,
                    prev: Some(prev_conf),
                });
            }
        }

        if self.tx_active {
            self.undo_log.push(UndoEntry::RestoreFact {
                record: rec,
                aspect_positions,
            });
        }

        // Cascade deletion of owned objects that have no other remaining holding link.
        for owned_id in owned_to_cascade {
            if !visited.contains(&owned_id)
                && self.objects.contains_key(&owned_id)
                && !self.has_holding_link(owned_id)
            {
                self.delete_object_visited(owned_id, visited)?;
            }
        }
        Ok(())
    }

    fn has_holding_link(&self, obj_id: ObjectId) -> bool {
        self.obj_facts
            .get(&obj_id)
            .map(|links| {
                links.iter().any(|&(fid, asp_idx)| {
                    self.facts
                        .get(&fid)
                        .and_then(|f| self.links.get(&f.link_id))
                        .and_then(|l| l.aspects.get(asp_idx))
                        .is_some_and(|a| a.form.hold)
                })
            })
            .unwrap_or(false)
    }

    /// Reorders a fact inside a `LIST` aspect (`MOVE` primitive in `abrisref.htm:4772-4854`).
    /// `new_pos` is 0-based (clamped to valid range).
    pub fn move_list_fact(
        &mut self,
        link_id: ObjectId,
        aspect_idx: usize,
        obj_id: ObjectId,
        fid: FactId,
        new_pos: usize,
    ) -> AbrialResult<()> {
        let ldef = self
            .links
            .get(&link_id)
            .ok_or_else(|| AbrialError::Schema(format!("unknown relation {link_id}")))?;
        if ldef.is_nucleo {
            return Err(AbrialError::ImmutableNucleo(format!(
                "cannot reorder Nucleo relation '{}'",
                ldef.name
            )));
        }
        let asp = ldef.aspects.get(aspect_idx).ok_or_else(|| {
            AbrialError::Schema(format!(
                "invalid aspect index {aspect_idx} on {}",
                ldef.name
            ))
        })?;
        if asp.form.aspect_type != AspectType::List {
            return Err(AbrialError::Schema(format!(
                "MOVE requires a LIST aspect, but '{}.{}' is {}",
                ldef.name, asp.name, asp.form.aspect_type
            )));
        }

        let bucket = self
            .aspect_obj_index
            .get_mut(&(link_id, aspect_idx, obj_id))
            .ok_or_else(|| AbrialError::Schema("fact not found in aspect bucket".to_string()))?;
        let old_idx = bucket
            .iter()
            .position(|&x| x == fid)
            .ok_or_else(|| AbrialError::Schema(format!("fact {fid} not found in list")))?;
        let old_order = bucket.clone();
        bucket.remove(old_idx);
        let target = new_pos.min(bucket.len());
        bucket.insert(target, fid);

        if self.tx_active {
            self.undo_log.push(UndoEntry::RestoreListOrder {
                link_id,
                aspect_idx,
                obj_id,
                old_order,
            });
        }
        Ok(())
    }

    // -------------------------------------------------------------------------
    // Transaction Savepoint & Rollback
    // -------------------------------------------------------------------------

    pub fn begin_transaction(&mut self) -> Savepoint {
        self.tx_active = true;
        self.undo_log.savepoint()
    }

    pub fn savepoint(&self) -> Savepoint {
        self.undo_log.savepoint()
    }

    /// Rolls back all network mutations recorded since `sp` in exact reverse order.
    pub fn rollback_to(&mut self, sp: Savepoint) {
        let entries = self.undo_log.pop_since(sp);
        let was_active = self.tx_active;
        self.tx_active = false;

        for entry in entries {
            match entry {
                UndoEntry::RemoveObject { id } => {
                    self.remove_object_raw(id);
                }
                UndoEntry::RestoreObject { record } => {
                    self.restore_object_raw(record);
                }
                UndoEntry::RenameObject { id, old_name } => {
                    if let Some(cur_name) = self.objects.get(&id).and_then(|o| o.name.clone()) {
                        self.apply_rename_raw(id, &cur_name, &old_name);
                        self.resort_incident_set_buckets(id);
                    }
                }
                UndoEntry::RestoreObjectValue {
                    id,
                    old_value,
                    old_class_id,
                } => {
                    let current_val = self.objects.get(&id).and_then(|o| o.value.clone());
                    let affected: Vec<(FactId, usize)> =
                        self.obj_facts.get(&id).cloned().unwrap_or_default();
                    if let Some(ref cv) = current_val {
                        for &(fid, asp_idx) in &affected {
                            if let Some(f) = self.facts.get(&fid) {
                                let mut empty = false;
                                if let Some(v) =
                                    self.aspect_val_index
                                        .get_mut(&(f.link_id, asp_idx, cv.clone()))
                                {
                                    v.retain(|&x| x != fid);
                                    empty = v.is_empty();
                                }
                                if empty {
                                    self.aspect_val_index
                                        .remove(&(f.link_id, asp_idx, cv.clone()));
                                }
                            }
                        }
                    }
                    if let Some(obj) = self.objects.get_mut(&id) {
                        obj.value = old_value.clone();
                        obj.class_id = old_class_id;
                    }
                    if let Some(ref ov) = old_value {
                        for &(fid, asp_idx) in &affected {
                            if let Some(f) = self.facts.get(&fid) {
                                self.aspect_val_index
                                    .entry((f.link_id, asp_idx, ov.clone()))
                                    .or_default()
                                    .push(fid);
                            }
                        }
                    }
                    self.resort_incident_set_buckets(id);
                }
                UndoEntry::RemoveFact { id } => {
                    self.active_events.retain(|&e| e != id);
                    let _ = self.retract_fact_internal(id, false);
                }
                UndoEntry::RestoreFact {
                    record,
                    aspect_positions,
                } => {
                    let ldef = self.links[&record.link_id].clone();
                    if record.is_event {
                        self.active_events.push(record.id);
                    }
                    self.index_fact_insert(record, &ldef, Some(&aspect_positions));
                }
                UndoEntry::RestoreListOrder {
                    link_id,
                    aspect_idx,
                    obj_id,
                    old_order,
                } => {
                    self.aspect_obj_index
                        .insert((link_id, aspect_idx, obj_id), old_order);
                }
                UndoEntry::RestoreFactProvenance { id, prev } => match prev {
                    Some(p) => {
                        self.fact_provenance.insert(id, p);
                    }
                    None => {
                        self.fact_provenance.remove(&id);
                    }
                },
                UndoEntry::RestoreFactTemporal { id, prev } => match prev {
                    Some(m) => {
                        self.fact_temporal.insert(id, m);
                    }
                    None => {
                        self.fact_temporal.remove(&id);
                    }
                },
                UndoEntry::RestoreFactConfidence { id, prev } => match prev {
                    Some(c) => {
                        self.fact_confidence.insert(id, c);
                    }
                    None => {
                        self.fact_confidence.remove(&id);
                    }
                },
            }
        }

        self.tx_active = was_active;
    }

    /// Commits the root transaction, automatically retracting all transient events (`rules.htm:92-93`)
    /// and cleaning up any unattached temporary `Value` objects allocated during rule evaluation.
    pub fn commit_transaction(&mut self) -> AbrialResult<()> {
        self.tx_active = false;
        let events: Vec<FactId> = self.active_events.drain(..).collect();
        for ev in events {
            if self.facts.contains_key(&ev) {
                self.retract_fact_internal(ev, false)?;
            }
        }
        let created_objs: Vec<ObjectId> = self
            .undo_log
            .slice_since(Savepoint(0))
            .iter()
            .filter_map(|e| match e {
                UndoEntry::RemoveObject { id } => Some(*id),
                _ => None,
            })
            .collect();
        for oid in created_objs {
            self.cleanup_orphan_value(oid);
        }
        self.undo_log.clear();
        Ok(())
    }

    /// Aborts the root transaction, rolling back everything since `sp` and clearing event state.
    pub fn abort_transaction(&mut self, sp: Savepoint) {
        self.rollback_to(sp);
        self.tx_active = false;
        self.active_events.clear();
        self.undo_log.clear();
    }
}
