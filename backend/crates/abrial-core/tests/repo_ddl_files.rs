use abrial_core::{export_ddl, load_ddl, Categ, Network, NucleoConfig, QueryOptions};
use std::fs;
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    // CARGO_MANIFEST_DIR = backend/crates/abrial-core -> repo root is ../../../
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("..")
}

#[test]
fn loads_real_class1_ab_and_roundtrips_canonically() {
    let path = repo_root().join("class1.AB");
    let src = fs::read_to_string(&path).expect("class1.AB must exist in repository root");

    let mut net = Network::new();
    let report = load_ddl(&mut net, &src, false).expect("class1.AB must parse and load cleanly");

    assert_eq!(report.classes_loaded, 5); // W, List, Parag, Group, Segm
    assert_eq!(report.links_loaded, 16); // Pof..Source (8) + HeaPar..Int (8) = 16 LINK declarations
    assert_eq!(report.facts_loaded, 278); // 8 CATEG + 270 ISA

    // Verify all 8 SUPER categories
    for super_cls in ["Part", "List", "N", "V", "Adj", "Adv", "Int", "W"] {
        let cid = net.class_id(super_cls).expect(super_cls);
        assert_eq!(net.class_def(cid).unwrap().categ, Categ::Super);
    }

    // Verify tricky class identifiers with apostrophes, hyphens, and dots (`N'`, `N-`, `W.`, `W-`, `W'`, `Int'`)
    for tricky in ["N'", "N-", "V'", "Int'", "W'", "W-", "W."] {
        assert!(
            net.class_id(tricky).is_some(),
            "missing class '{tricky}' from class1.AB"
        );
    }
    assert!(net.is_subclass_of(net.class_id("W.").unwrap(), net.class_id("W").unwrap()));
    assert!(net.is_subclass_of(net.class_id("N'").unwrap(), net.class_id("List").unwrap()));

    // Verify all 7 LINK/CLASS namespace collisions coexist cleanly
    for dual in ["Ref", "Source", "N", "V", "Adj", "Adv", "Int"] {
        assert!(net.class_id(dual).is_some(), "class {dual} missing");
        assert!(net.link_id(dual).is_some(), "link {dual} missing");
        assert_ne!(net.class_id(dual), net.link_id(dual));
    }

    // Verify forward GENLK resolution on Parag, Group, Segm
    assert_eq!(
        net.class_def(net.class_id("Parag").unwrap())
            .unwrap()
            .genlk_id,
        net.link_id("HeaPar")
    );
    assert_eq!(
        net.class_def(net.class_id("Group").unwrap())
            .unwrap()
            .genlk_id,
        net.link_id("ParGro")
    );
    assert_eq!(
        net.class_def(net.class_id("Segm").unwrap())
            .unwrap()
            .genlk_id,
        net.link_id("GroSeg")
    );

    // Verify multi-word aspect names (`Part of`, `Part of speach`, `relate to`, `Inton-s`)
    let heapar = net.link_def(net.link_id("HeaPar").unwrap()).unwrap();
    assert_eq!(heapar.aspects[0].name, "Part of speach");
    let pof = net.link_def(net.link_id("Pof").unwrap()).unwrap();
    assert_eq!(pof.aspects[0].name, "Part of");

    // Reflexive query on class1.AB: count direct subclasses of `List` (N, V, Adj, Adv, Int = 5)
    let qr = net
        .query_str("ISA(Sub, List)", QueryOptions::default())
        .unwrap();
    assert_eq!(qr.rows.len(), 5);

    // Round-trip: export -> reload into fresh Network -> verify identical counts!
    let exported = export_ddl(&net);
    let mut reloaded = Network::new();
    load_ddl(&mut reloaded, &exported, false).expect("exported class1.AB must reload cleanly");
    assert_eq!(reloaded.stats().user_classes, net.stats().user_classes);
    assert_eq!(reloaded.stats().user_links, net.stats().user_links);
    assert!(reloaded.is_subclass_of(
        reloaded.class_id("W.").unwrap(),
        reloaded.class_id("W").unwrap()
    ));
}

#[test]
fn loads_real_testdb_ab_in_v3_mode_and_rejects_in_strict_v16() {
    let path = repo_root().join("TestDB.ab");
    let src = fs::read_to_string(&path).expect("TestDB.ab must exist in repository root");

    // Default v3.0 mode supports NICKNAME & COMMENT on CLASS:CLASS
    let mut net = Network::new();
    let rep = load_ddl(&mut net, &src, false).expect("TestDB.ab must load in default v3.0 mode");
    assert_eq!(rep.facts_loaded, 2);

    let nick = net
        .query_str("NICKNAME(CLASS:CLASS, Name)", QueryOptions::default())
        .unwrap();
    assert_eq!(nick.rows.len(), 1);
    assert_eq!(nick.rows[0].bindings["Name"], "\"TestDB\"");

    let comm = net
        .query_str("COMMENT(CLASS:CLASS, Text)", QueryOptions::default())
        .unwrap();
    assert_eq!(comm.rows.len(), 1);
    assert_eq!(
        comm.rows[0].bindings["Text"],
        "\"Test Database for Analysis\""
    );

    // Strict v1.6 mode rejects undeclared NICKNAME/COMMENT (`nucleo.htm` parity check)
    let mut strict = Network::with_config(NucleoConfig { strict_v16: true }).unwrap();
    assert!(load_ddl(&mut strict, &src, false).is_err());
}
