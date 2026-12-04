//! Database macro library (`MACRO\MACRO`) stored cleanly as user objects/facts inside `Network`
//! (`abrisman.htm:1627-1637`), without mutating `Nucleo`.

use abrial_core::{AbrialResult, AspectInput, AspectType, LinkType, Network, ObjectId, Value};

/// One macro stored in the `MACRO\MACRO` library of a `Network`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbMacroRecord {
    pub object_id: ObjectId,
    pub name: String,
    pub body: String,
}

/// Ensures the user-level `MACRO:CLASS()` and `MACRO:LINK(MACRO:&MACRO, BODY:[STR])`
/// descriptors exist in `net` (idempotent; leaves `Nucleo` completely untouched).
pub fn ensure_macro_schema(net: &mut Network) -> AbrialResult<(ObjectId, ObjectId)> {
    let cls_id = if let Some(cid) = net.class_id("MACRO") {
        cid
    } else {
        net.define_class("MACRO", Vec::new(), None)?
    };

    let link_id = if let Some(lid) = net.link_id("MACRO") {
        lid
    } else {
        let str_cls = net.nucleo().str_cls;
        net.define_link(
            "MACRO",
            LinkType::Real,
            vec![
                AspectInput {
                    name: "MACRO".to_string(),
                    aspect_type: AspectType::Uniq,
                    hold: false,
                    is_ref: true,
                    is_source: false,
                    domain_class: cls_id,
                    param_names: Vec::new(),
                },
                AspectInput {
                    name: "BODY".to_string(),
                    aspect_type: AspectType::Target,
                    hold: false,
                    is_ref: false,
                    is_source: false,
                    domain_class: str_cls,
                    param_names: Vec::new(),
                },
            ],
            Vec::new(),
        )?
    };

    Ok((cls_id, link_id))
}

/// Locates `(macro_class_id, macro_link_id, macro_slot_idx, body_slot_idx)` if the DB defines `MACRO\MACRO`.
fn find_macro_schema(net: &Network) -> Option<(ObjectId, ObjectId, usize, usize)> {
    let cls_id = net.class_id("MACRO")?;
    let link_id = net.link_id("MACRO")?;
    let ldef = net.link_def(link_id)?;
    if ldef.arity() != 2 {
        return None;
    }
    let str_cls = net.nucleo().str_cls;
    let a0 = &ldef.aspects[0];
    let a1 = &ldef.aspects[1];
    if net.is_subclass_of(cls_id, a0.form.domain_class)
        && net.is_subclass_of(str_cls, a1.form.domain_class)
    {
        Some((cls_id, link_id, 0, 1))
    } else if net.is_subclass_of(cls_id, a1.form.domain_class)
        && net.is_subclass_of(str_cls, a0.form.domain_class)
    {
        Some((cls_id, link_id, 1, 0))
    } else {
        None
    }
}

/// Reads the body of a named macro from the DB `MACRO\MACRO` library if present.
pub fn get_db_macro(net: &Network, name: &str) -> Option<String> {
    let (cls_id, link_id, macro_idx, body_idx) = find_macro_schema(net)?;
    let obj_id = net.find_item(cls_id, name)?;
    let fids = net.facts_for_slot_arg(link_id, macro_idx, obj_id);
    let fid = *fids.first()?;
    let fact = net.fact(fid)?;
    let val_id = *fact.args.get(body_idx)?;
    let val_obj = net.object(val_id)?;
    val_obj.value.as_ref().map(Value::to_abrial_string)
}

/// Lists all macros stored in the DB `MACRO\MACRO` library sorted by name.
pub fn list_db_macros(net: &Network) -> Vec<DbMacroRecord> {
    let Some((cls_id, link_id, macro_idx, body_idx)) = find_macro_schema(net) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let Ok(oids) = net.objects_of_class(cls_id, true) else {
        return Vec::new();
    };
    for oid in oids {
        let Some(rec) = net.object(oid) else { continue };
        let Some(name) = rec.name.clone() else {
            continue;
        };
        let body = net
            .facts_for_slot_arg(link_id, macro_idx, oid)
            .first()
            .and_then(|&fid| net.fact(fid))
            .and_then(|f| f.args.get(body_idx).copied())
            .and_then(|vid| net.object(vid))
            .and_then(|v| v.value.as_ref())
            .map(Value::to_abrial_string)
            .unwrap_or_default();
        out.push(DbMacroRecord {
            object_id: oid,
            name,
            body,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Creates or updates a named macro in the DB `MACRO\MACRO` library.
pub fn upsert_db_macro(net: &mut Network, name: &str, body: &str) -> AbrialResult<DbMacroRecord> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(abrial_core::AbrialError::Schema(
            "macro name cannot be empty".to_string(),
        ));
    }
    ensure_macro_schema(net)?;
    let (cls_id, link_id, macro_idx, body_idx) = find_macro_schema(net).ok_or_else(|| {
        abrial_core::AbrialError::Schema(
            "MACRO link must be a binary relation between MACRO and STR".to_string(),
        )
    })?;

    let obj_id = net.get_or_create_item(cls_id, trimmed)?;
    let existing = net.facts_for_slot_arg(link_id, macro_idx, obj_id);
    if let Some(&fid) = existing.first() {
        if let Some(val_id) = net.fact(fid).and_then(|f| f.args.get(body_idx).copied()) {
            net.set_object_value(val_id, Value::Str(body.to_string()))?;
            return Ok(DbMacroRecord {
                object_id: obj_id,
                name: trimmed.to_string(),
                body: body.to_string(),
            });
        }
    }

    let val_id = net.create_value_object(Value::Str(body.to_string()));
    let args = if macro_idx == 0 {
        vec![obj_id, val_id]
    } else {
        vec![val_id, obj_id]
    };
    net.assert_fact(link_id, args)?;
    Ok(DbMacroRecord {
        object_id: obj_id,
        name: trimmed.to_string(),
        body: body.to_string(),
    })
}

/// Deletes a named macro from the DB `MACRO\MACRO` library. Returns `true` if deleted.
pub fn delete_db_macro(net: &mut Network, name: &str) -> AbrialResult<bool> {
    let Some((cls_id, _, _, _)) = find_macro_schema(net) else {
        return Ok(false);
    };
    let Some(obj_id) = net.find_item(cls_id, name.trim()) else {
        return Ok(false);
    };
    net.delete_object(obj_id)?;
    Ok(true)
}
