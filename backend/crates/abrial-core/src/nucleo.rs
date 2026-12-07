use crate::error::AbrialResult;
use crate::ids::{AspectType, Categ, LinkType, ObjectId};
use crate::storage::{AspectInput, Network};

/// Object IDs of all immutable core descriptors bootstrapped into every `Network` (`nucleo.htm`).
#[derive(Debug, Clone)]
pub struct NucleoIds {
    // Core classes (24 documented + 3 legacy/auxiliary in DDL dump = 27)
    pub tobj: ObjectId,
    pub class: ObjectId,
    pub slot: ObjectId,
    pub link: ObjectId,
    pub categ: ObjectId,
    pub atype: ObjectId,
    pub ltype: ObjectId,
    pub rule: ObjectId,
    pub alt: ObjectId,
    pub cond: ObjectId,
    pub acond: ObjectId,
    pub rcond: ObjectId,
    pub ralt: ObjectId,
    pub vari: ObjectId,
    pub rvar: ObjectId,
    pub amem: ObjectId,
    pub rarg: ObjectId,
    pub ref_cls: ObjectId,
    pub liter: ObjectId,
    pub aval: ObjectId,
    pub int: ObjectId,
    pub num: ObjectId,
    pub str_cls: ObjectId,
    pub key_cls: ObjectId,
    pub akey: ObjectId,
    pub key_legacy: ObjectId,
    pub var_legacy: ObjectId,

    // Core category objects (`CATEG`)
    pub categ_item: ObjectId,
    pub categ_data: ObjectId,
    pub categ_super: ObjectId,
    pub categ_value: ObjectId,

    // Core aspect-type objects (`ATYPE`)
    pub atype_uniq: ObjectId,
    pub atype_set: ObjectId,
    pub atype_list: ObjectId,
    pub atype_target: ObjectId,

    // Core link-type objects (`LTYPE`)
    pub ltype_real: ObjectId,
    pub ltype_virt: ObjectId,
    pub ltype_prim: ObjectId,
    pub ltype_event: ObjectId,

    // Core REAL relations (metamodel)
    pub rel_name: ObjectId,
    pub rel_genlk: ObjectId,
    pub rel_domain: ObjectId,
    pub rel_isa: ObjectId,
    pub rel_categ: ObjectId,
    pub rel_ltype: ObjectId,
    pub rel_aname: ObjectId,
    pub rel_sl_lk: ObjectId,
    pub rel_keys: ObjectId,
    pub rel_aspkey: ObjectId,
    pub rel_atype: ObjectId,
    pub rel_hold: ObjectId,
    pub rel_poly: ObjectId,
    pub rel_local: ObjectId,
    pub rel_sour: ObjectId,
    pub rel_alts: ObjectId,
    pub rel_alva: ObjectId,
    pub rel_vname: ObjectId,
    pub rel_varis: ObjectId,
    pub rel_condi: ObjectId,
    pub rel_pred: ObjectId,
    pub rel_mems: ObjectId,
    pub rel_robj: ObjectId,
    pub rel_lval: ObjectId,
    pub rel_rconds: ObjectId,
    pub rel_ralts: ObjectId,
    pub rel_rvars: ObjectId,
    pub rel_rargs: ObjectId,
    pub rel_rpred: ObjectId,
    pub rel_racts: ObjectId,
    pub rel_neg: ObjectId,
    pub rel_once: ObjectId,
    pub rel_rep: ObjectId,

    // Core UI/presentation metadata REAL relations (`nucleo.htm:870-910`)
    pub rel_bodyatr: ObjectId,
    pub rel_rootatr: ObjectId,
    pub rel_title: ObjectId,
    pub rel_titlr: ObjectId,
    pub rel_mask: ObjectId,
    pub rel_no_txt: ObjectId,
    pub rel_wide: ObjectId,
    pub rel_wider: ObjectId,

    // Optional Abrial 3.0 metadata relations (disabled when `strict_v16 = true`)
    pub rel_nickname: Option<ObjectId>,
    pub rel_comment: Option<ObjectId>,

    // All 19 built-in primitive relations (`PRIM`) + optional v3.0 primitives (`MOD`, `STRLEN`)
    pub prim_add: ObjectId,
    pub prim_sub: ObjectId,
    pub prim_mul: ObjectId,
    pub prim_div: ObjectId,
    pub prim_cat: ObjectId,
    pub prim_int: ObjectId,
    pub prim_num: ObjectId,
    pub prim_str: ObjectId,
    pub prim_toint: ObjectId,
    pub prim_tonum: ObjectId,
    pub prim_tostr: ObjectId,
    pub prim_eq: ObjectId,
    pub prim_ne: ObjectId,
    pub prim_gt: ObjectId,
    pub prim_ge: ObjectId,
    pub prim_lt: ObjectId,
    pub prim_le: ObjectId,
    pub prim_let: ObjectId,
    pub prim_set: ObjectId,
    pub prim_mod: Option<ObjectId>,
    pub prim_strlen: Option<ObjectId>,
}

impl NucleoIds {
    pub fn categ_obj(&self, categ: Categ) -> ObjectId {
        match categ {
            Categ::Item => self.categ_item,
            Categ::Data => self.categ_data,
            Categ::Super => self.categ_super,
            Categ::Value => self.categ_value,
        }
    }

    pub fn atype_obj(&self, atype: AspectType) -> ObjectId {
        match atype {
            AspectType::Uniq => self.atype_uniq,
            AspectType::Set => self.atype_set,
            AspectType::List => self.atype_list,
            AspectType::Target => self.atype_target,
        }
    }

    pub fn ltype_obj(&self, ltype: LinkType) -> ObjectId {
        match ltype {
            LinkType::Real => self.ltype_real,
            LinkType::Virt => self.ltype_virt,
            LinkType::Prim => self.ltype_prim,
            LinkType::Event => self.ltype_event,
        }
    }

    /// Returns `true` if `cid` is a Nucleo schema or AST descriptor class (`CLASS`, `LINK`, `SLOT`,
    /// `RULE`, `KEY_`, `ALT`, `COND`, `RALT`, `RCOND`, `VARI`, `RVAR`, `REF`, `LITER`).
    pub fn is_meta_class(&self, cid: ObjectId) -> bool {
        cid == self.class
            || cid == self.link
            || cid == self.slot
            || cid == self.rule
            || cid == self.key_cls
            || cid == self.alt
            || cid == self.cond
            || cid == self.ralt
            || cid == self.rcond
            || cid == self.vari
            || cid == self.rvar
            || cid == self.ref_cls
            || cid == self.liter
    }

    /// Returns `true` if `lid` is an automatically materialized reflexive metamodel link
    /// (excluded from user `.AB` data export and default user `GET /facts`/`GET /graph` views,
    /// while remaining fully queryable via `query_str` / `include_nucleo=true`).
    /// Note: User-authored metadata links (`NICKNAME`, `COMMENT`, `TITLE`, `MASK`, `WIDE`, etc.)
    /// return `false` so their user facts round-trip losslessly in `.AB` exports.
    pub fn is_auto_reflexive_link(&self, lid: ObjectId) -> bool {
        lid == self.rel_name
            || lid == self.rel_genlk
            || lid == self.rel_domain
            || lid == self.rel_isa
            || lid == self.rel_categ
            || lid == self.rel_ltype
            || lid == self.rel_aname
            || lid == self.rel_sl_lk
            || lid == self.rel_keys
            || lid == self.rel_aspkey
            || lid == self.rel_atype
            || lid == self.rel_hold
            || lid == self.rel_poly
            || lid == self.rel_local
            || lid == self.rel_sour
            || lid == self.rel_alts
            || lid == self.rel_alva
            || lid == self.rel_vname
            || lid == self.rel_varis
            || lid == self.rel_condi
            || lid == self.rel_pred
            || lid == self.rel_mems
            || lid == self.rel_robj
            || lid == self.rel_lval
            || lid == self.rel_rconds
            || lid == self.rel_ralts
            || lid == self.rel_rvars
            || lid == self.rel_rargs
            || lid == self.rel_rpred
            || lid == self.rel_racts
            || lid == self.rel_neg
            || lid == self.rel_once
            || lid == self.rel_rep
    }
}

/// Bootstraps the immutable reflexive Nucleo metamodel into an empty `Network`.
pub(crate) fn bootstrap_nucleo(net: &mut Network) -> AbrialResult<NucleoIds> {
    // 1. Register core classes first (bootstrap mode bypasses reflexive fact emission until core links exist).
    let class = net.register_bootstrap_class("CLASS", Categ::Item);
    let tobj = net.register_bootstrap_class("TOBJ", Categ::Super);
    let slot = net.register_bootstrap_class("SLOT", Categ::Item);
    let link = net.register_bootstrap_class("LINK", Categ::Item);
    let categ = net.register_bootstrap_class("CATEG", Categ::Item);
    let atype = net.register_bootstrap_class("ATYPE", Categ::Item);
    let ltype = net.register_bootstrap_class("LTYPE", Categ::Item);
    let rule = net.register_bootstrap_class("RULE", Categ::Item);
    let alt = net.register_bootstrap_class("ALT", Categ::Data);
    let cond = net.register_bootstrap_class("COND", Categ::Data);
    let acond = net.register_bootstrap_class("ACOND", Categ::Super);
    let rcond = net.register_bootstrap_class("RCOND", Categ::Data);
    let ralt = net.register_bootstrap_class("RALT", Categ::Data);
    let vari = net.register_bootstrap_class("VARI", Categ::Item);
    let rvar = net.register_bootstrap_class("RVAR", Categ::Item);
    let amem = net.register_bootstrap_class("AMEM", Categ::Super);
    let rarg = net.register_bootstrap_class("RARG", Categ::Super);
    let ref_cls = net.register_bootstrap_class("REF", Categ::Data);
    let liter = net.register_bootstrap_class("LITER", Categ::Data);
    let aval = net.register_bootstrap_class("AVAL", Categ::Super);
    let int = net.register_bootstrap_class("INT", Categ::Value);
    let num = net.register_bootstrap_class("NUM", Categ::Value);
    let str_cls = net.register_bootstrap_class("STR", Categ::Value);
    let key_cls = net.register_bootstrap_class("KEY_", Categ::Data);
    let akey = net.register_bootstrap_class("AKEY", Categ::Super);
    let key_legacy = net.register_bootstrap_class("KEY", Categ::Item);
    let var_legacy = net.register_bootstrap_class("VAR", Categ::Item);

    // Fix class_id of all bootstrap CLASS descriptors to `class`.
    net.fix_bootstrap_class_descriptors(class);

    // 2. Register core enum instances (`CATEG`, `ATYPE`, `LTYPE`).
    let categ_item = net.register_bootstrap_item(categ, "ITEM");
    let categ_data = net.register_bootstrap_item(categ, "DATA");
    let categ_super = net.register_bootstrap_item(categ, "SUPER");
    let categ_value = net.register_bootstrap_item(categ, "VALUE");

    let atype_uniq = net.register_bootstrap_item(atype, "UNIQ");
    let atype_set = net.register_bootstrap_item(atype, "SET");
    let atype_list = net.register_bootstrap_item(atype, "LIST");
    let atype_target = net.register_bootstrap_item(atype, "TARGET");

    let ltype_real = net.register_bootstrap_item(ltype, "REAL");
    let ltype_virt = net.register_bootstrap_item(ltype, "VIRT");
    let ltype_prim = net.register_bootstrap_item(ltype, "PRIM");
    let ltype_event = net.register_bootstrap_item(ltype, "EVENT");

    // 3. Register core ISA multiple inheritance (`nucleo.htm:983-999`).
    let core_isa = [
        (int, aval),
        (num, aval),
        (str_cls, aval),
        (cond, acond),
        (rcond, acond),
        (liter, amem),
        (liter, rarg),
        (ref_cls, amem),
        (ref_cls, rarg),
        (vari, amem),
        (var_legacy, amem),
        (rvar, rarg),
        (key_cls, akey),
        (key_legacy, akey),
    ];
    for (sub, sup) in core_isa {
        net.add_bootstrap_isa(sub, sup);
    }

    // Helper closures for defining core aspects.
    let ref_set = |name: &str, dom: ObjectId| AspectInput {
        name: name.to_string(),
        param_names: Vec::new(),
        aspect_type: AspectType::Set,
        hold: false,
        is_ref: true,
        is_source: false,
        domain_class: dom,
    };
    let ref_uniq = |name: &str, dom: ObjectId| AspectInput {
        name: name.to_string(),
        param_names: Vec::new(),
        aspect_type: AspectType::Uniq,
        hold: false,
        is_ref: true,
        is_source: false,
        domain_class: dom,
    };
    let ref_list = |name: &str, dom: ObjectId| AspectInput {
        name: name.to_string(),
        param_names: Vec::new(),
        aspect_type: AspectType::List,
        hold: false,
        is_ref: true,
        is_source: false,
        domain_class: dom,
    };
    let target = |name: &str, dom: ObjectId| AspectInput {
        name: name.to_string(),
        param_names: Vec::new(),
        aspect_type: AspectType::Target,
        hold: false,
        is_ref: true,
        is_source: false,
        domain_class: dom,
    };
    let source = |name: &str, dom: ObjectId| AspectInput {
        name: name.to_string(),
        param_names: Vec::new(),
        aspect_type: AspectType::Uniq,
        hold: false,
        is_ref: true,
        is_source: true,
        domain_class: dom,
    };

    // 4. Register core REAL metamodel relations (`nucleo.htm:827-980`).
    let rel_name = net.register_bootstrap_link(
        link,
        slot,
        "NAME",
        LinkType::Real,
        vec![
            ref_set("ITEMS", class),
            target("NAME", str_cls),
            ref_uniq("OBJ", tobj),
        ],
    );
    let rel_genlk = net.register_bootstrap_link(
        link,
        slot,
        "GENLK",
        LinkType::Real,
        vec![ref_uniq("CLASS", class), ref_set("LINK", link)],
    );
    let rel_domain = net.register_bootstrap_link(
        link,
        slot,
        "DOMAIN",
        LinkType::Real,
        vec![ref_uniq("SLOT", slot), ref_set("CLASS", class)],
    );
    let rel_isa = net.register_bootstrap_link(
        link,
        slot,
        "ISA",
        LinkType::Real,
        vec![ref_set("SUB", class), ref_set("SUPER", class)],
    );
    let rel_categ = net.register_bootstrap_link(
        link,
        slot,
        "CATEG",
        LinkType::Real,
        vec![ref_uniq("CLASS", class), ref_set("CATEG", categ)],
    );
    let rel_ltype = net.register_bootstrap_link(
        link,
        slot,
        "LTYPE",
        LinkType::Real,
        vec![ref_uniq("LINK", link), ref_set("LTYPE", ltype)],
    );
    let rel_aname = net.register_bootstrap_link(
        link,
        slot,
        "ANAME",
        LinkType::Real,
        vec![
            ref_set("ASPECTS", link),
            target("ANAM2", str_cls),
            ref_uniq("ASPOFLK", slot),
        ],
    );
    let rel_sl_lk = net.register_bootstrap_link(
        link,
        slot,
        "SL_LK",
        LinkType::Real,
        vec![ref_list("LINK_SLOTS", link), ref_uniq("SLOT_LINK", slot)],
    );
    let rel_keys = net.register_bootstrap_link(
        link,
        slot,
        "KEYS",
        LinkType::Real,
        vec![ref_list("KEYS", link), ref_uniq("RELAT", akey)],
    );
    let rel_aspkey = net.register_bootstrap_link(
        link,
        slot,
        "ASPKEY",
        LinkType::Real,
        vec![ref_set("ASPKEY", slot), ref_list("KEYASP", akey)],
    );
    let rel_atype = net.register_bootstrap_link(
        link,
        slot,
        "ATYPE",
        LinkType::Real,
        vec![ref_uniq("SLOT", slot), ref_set("ATYPE", atype)],
    );
    let rel_hold = net.register_bootstrap_link(
        link,
        slot,
        "HOLD",
        LinkType::Real,
        vec![ref_set("SLOT", slot)],
    );
    let rel_poly = net.register_bootstrap_link(
        link,
        slot,
        "POLY",
        LinkType::Real,
        vec![ref_set("SLOT", slot)],
    );
    let rel_local = net.register_bootstrap_link(
        link,
        slot,
        "LOCAL",
        LinkType::Real,
        vec![ref_set("SLOT", slot)],
    );
    let rel_sour = net.register_bootstrap_link(
        link,
        slot,
        "SOUR",
        LinkType::Real,
        vec![ref_set("SLOT", slot)],
    );
    let rel_alts = net.register_bootstrap_link(
        link,
        slot,
        "ALTS",
        LinkType::Real,
        vec![ref_list("LINK", link), ref_uniq("ALT", alt)],
    );
    let rel_alva = net.register_bootstrap_link(
        link,
        slot,
        "ALVA",
        LinkType::Real,
        vec![ref_list("ALT", alt), ref_set("VARI", vari)],
    );
    let rel_vname = net.register_bootstrap_link(
        link,
        slot,
        "VNAME",
        LinkType::Real,
        vec![
            ref_set("VARIABLES", link),
            target("VNAM2", str_cls),
            ref_uniq("VAR_OF_REL", vari),
        ],
    );
    let rel_varis = net.register_bootstrap_link(
        link,
        slot,
        "VARIS",
        LinkType::Real,
        vec![ref_list("VARIS", slot), ref_set("VAR_OF", vari)],
    );
    let rel_condi = net.register_bootstrap_link(
        link,
        slot,
        "CONDI",
        LinkType::Real,
        vec![ref_list("ALT", alt), ref_uniq("COND", cond)],
    );
    let rel_pred = net.register_bootstrap_link(
        link,
        slot,
        "PRED",
        LinkType::Real,
        vec![ref_uniq("COND", cond), ref_set("LINK", link)],
    );
    let rel_mems = net.register_bootstrap_link(
        link,
        slot,
        "MEMS",
        LinkType::Real,
        vec![ref_list("COND", cond), ref_set("AMEM", amem)],
    );
    let rel_robj = net.register_bootstrap_link(
        link,
        slot,
        "ROBJ",
        LinkType::Real,
        vec![ref_uniq("REF", ref_cls), ref_set("TOBJ", tobj)],
    );
    let rel_lval = net.register_bootstrap_link(
        link,
        slot,
        "LVAL",
        LinkType::Real,
        vec![ref_uniq("LITER", liter), ref_set("AVAL", aval)],
    );
    let rel_rconds = net.register_bootstrap_link(
        link,
        slot,
        "RCONDS",
        LinkType::Real,
        vec![ref_list("RULE", rule), ref_uniq("RCOND", rcond)],
    );
    let rel_ralts = net.register_bootstrap_link(
        link,
        slot,
        "RALTS",
        LinkType::Real,
        vec![ref_list("RULE", rule), ref_uniq("RALT", ralt)],
    );
    let rel_rvars = net.register_bootstrap_link(
        link,
        slot,
        "RVARS",
        LinkType::Real,
        vec![
            ref_set("VARS", rule),
            target("VNAME", str_cls),
            ref_uniq("RULE", rvar),
        ],
    );
    let rel_rargs = net.register_bootstrap_link(
        link,
        slot,
        "RARGS",
        LinkType::Real,
        vec![ref_list("RCOND", rcond), ref_set("RARG", rarg)],
    );
    let rel_rpred = net.register_bootstrap_link(
        link,
        slot,
        "RPRED",
        LinkType::Real,
        vec![ref_uniq("RCOND", rcond), ref_set("LINK", link)],
    );
    let rel_racts = net.register_bootstrap_link(
        link,
        slot,
        "RACTS",
        LinkType::Real,
        vec![ref_list("RALT", ralt), ref_uniq("RCOND", rcond)],
    );
    let rel_neg = net.register_bootstrap_link(
        link,
        slot,
        "NEG",
        LinkType::Real,
        vec![ref_set("ACOND", acond)],
    );
    let rel_once = net.register_bootstrap_link(
        link,
        slot,
        "ONCE",
        LinkType::Real,
        vec![ref_set("ACOND", acond)],
    );
    let rel_rep = net.register_bootstrap_link(
        link,
        slot,
        "REP",
        LinkType::Real,
        vec![ref_set("ACOND", acond)],
    );

    // Core UI/presentation metadata REAL relations (`nucleo.htm:870-910`).
    let rel_bodyatr = net.register_bootstrap_link(
        link,
        slot,
        "BODYATR",
        LinkType::Real,
        vec![ref_uniq("BODYATR", class), ref_set("BODY_OF", slot)],
    );
    let rel_rootatr = net.register_bootstrap_link(
        link,
        slot,
        "ROOTATR",
        LinkType::Real,
        vec![ref_uniq("ROOTATR", class), ref_set("ROOT_OF", slot)],
    );
    let rel_title = net.register_bootstrap_link(
        link,
        slot,
        "TITLE",
        LinkType::Real,
        vec![ref_uniq("TITLE", slot), ref_uniq("TITLE_OF", str_cls)],
    );
    let rel_titlr = net.register_bootstrap_link(
        link,
        slot,
        "TITLR",
        LinkType::Real,
        vec![ref_uniq("TITLER", slot), ref_uniq("TITLEROF", str_cls)],
    );
    let rel_mask = net.register_bootstrap_link(
        link,
        slot,
        "MASK",
        LinkType::Real,
        vec![ref_uniq("MASK", slot), ref_uniq("MASK_OF", str_cls)],
    );
    let rel_no_txt = net.register_bootstrap_link(
        link,
        slot,
        "NO_TXT",
        LinkType::Real,
        vec![ref_uniq("NO_TXT", slot), ref_uniq("NO_TXT_OF", str_cls)],
    );
    let rel_wide = net.register_bootstrap_link(
        link,
        slot,
        "WIDE",
        LinkType::Real,
        vec![ref_uniq("WIDE", slot), ref_uniq("WIDE_OF", int)],
    );
    let rel_wider = net.register_bootstrap_link(
        link,
        slot,
        "WIDER",
        LinkType::Real,
        vec![ref_uniq("WIDER", slot), ref_uniq("WIDER_OF", int)],
    );

    // Register core `GENLK` naming relations for `SLOT`, `VARI`, and `RVAR` (`nucleo.htm:837-868`).
    net.set_bootstrap_genlk(slot, "ANAME", rel_aname);
    net.set_bootstrap_genlk(vari, "VNAME", rel_vname);
    net.set_bootstrap_genlk(rvar, "RVARS", rel_rvars);

    // Optional Abrial 3.0 metadata relations (used by `TestDB.ab` and `abrisref.htm:1179`).
    let (rel_nickname, rel_comment) = if net.config().strict_v16 {
        (None, None)
    } else {
        let nick = net.register_bootstrap_link(
            link,
            slot,
            "NICKNAME",
            LinkType::Real,
            vec![ref_uniq("OBJ", tobj), target("NICKNAME", str_cls)],
        );
        let comm = net.register_bootstrap_link(
            link,
            slot,
            "COMMENT",
            LinkType::Real,
            vec![ref_uniq("OBJ", tobj), target("COMMENT", str_cls)],
        );
        (Some(nick), Some(comm))
    };

    // 5. Register all 19 built-in primitive relations (`vr.htm:276-429`, `ddl.htm:584-659`).
    let strict_v16 = net.config().strict_v16;
    let mut reg_prim = |name: &str, a1: AspectInput, a2: AspectInput| {
        net.register_bootstrap_link(link, slot, name, LinkType::Prim, vec![a1, a2])
    };
    let prim_add = reg_prim("ADD", source("X", aval), source("Y", aval));
    let prim_sub = reg_prim("SUB", source("X", aval), source("Y", aval));
    let prim_mul = reg_prim("MUL", source("X", aval), source("Y", aval));
    let prim_div = reg_prim("DIV", source("X", aval), source("Y", aval));
    let prim_cat = reg_prim("CAT", source("X", str_cls), source("Y", aval));
    let prim_int = reg_prim("INT", target("X", int), source("Y", aval));
    let prim_num = reg_prim("NUM", target("X", num), source("Y", aval));
    let prim_str = reg_prim("STR", target("X", str_cls), source("Y", aval));
    let prim_toint = reg_prim("TOINT", target("X", int), source("Y", aval));
    let prim_tonum = reg_prim("TONUM", target("X", num), source("Y", aval));
    let prim_tostr = reg_prim("TOSTR", target("X", str_cls), source("Y", aval));
    let prim_eq = reg_prim("EQ", source("X", tobj), source("Y", tobj));
    let prim_ne = reg_prim("NE", source("X", tobj), source("Y", tobj));
    let prim_gt = reg_prim("GT", source("X", aval), source("Y", aval));
    let prim_ge = reg_prim("GE", source("X", aval), source("Y", aval));
    let prim_lt = reg_prim("LT", source("X", aval), source("Y", aval));
    let prim_le = reg_prim("LE", source("X", aval), source("Y", aval));
    let prim_let = reg_prim("LET", source("X", aval), source("Y", aval));
    let prim_set = reg_prim("SET", source("X", tobj), source("Y", tobj));
    let (prim_mod, prim_strlen) = if strict_v16 {
        (None, None)
    } else {
        let p_mod = reg_prim("MOD", source("X", aval), source("Y", aval));
        let p_strlen = reg_prim("STRLEN", target("X", int), source("Y", aval));
        (Some(p_mod), Some(p_strlen))
    };

    let ids = NucleoIds {
        tobj,
        class,
        slot,
        link,
        categ,
        atype,
        ltype,
        rule,
        alt,
        cond,
        acond,
        rcond,
        ralt,
        vari,
        rvar,
        amem,
        rarg,
        ref_cls,
        liter,
        aval,
        int,
        num,
        str_cls,
        key_cls,
        akey,
        key_legacy,
        var_legacy,
        categ_item,
        categ_data,
        categ_super,
        categ_value,
        atype_uniq,
        atype_set,
        atype_list,
        atype_target,
        ltype_real,
        ltype_virt,
        ltype_prim,
        ltype_event,
        rel_name,
        rel_genlk,
        rel_domain,
        rel_isa,
        rel_categ,
        rel_ltype,
        rel_aname,
        rel_sl_lk,
        rel_keys,
        rel_aspkey,
        rel_atype,
        rel_hold,
        rel_poly,
        rel_local,
        rel_sour,
        rel_alts,
        rel_alva,
        rel_vname,
        rel_varis,
        rel_condi,
        rel_pred,
        rel_mems,
        rel_robj,
        rel_lval,
        rel_rconds,
        rel_ralts,
        rel_rvars,
        rel_rargs,
        rel_rpred,
        rel_racts,
        rel_neg,
        rel_once,
        rel_rep,
        rel_bodyatr,
        rel_rootatr,
        rel_title,
        rel_titlr,
        rel_mask,
        rel_no_txt,
        rel_wide,
        rel_wider,
        rel_nickname,
        rel_comment,
        prim_add,
        prim_sub,
        prim_mul,
        prim_div,
        prim_cat,
        prim_int,
        prim_num,
        prim_str,
        prim_toint,
        prim_tonum,
        prim_tostr,
        prim_eq,
        prim_ne,
        prim_gt,
        prim_ge,
        prim_lt,
        prim_le,
        prim_let,
        prim_set,
        prim_mod,
        prim_strlen,
    };

    // Core reflexive facts are emitted immediately after `Network::with_config` installs `ids`.
    Ok(ids)
}
