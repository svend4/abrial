use std::path::PathBuf;
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("..")
}

fn abrial_bin() -> &'static str {
    env!("CARGO_BIN_EXE_abrial")
}

#[test]
fn cli_check_and_inspect_class1_and_testdb() {
    let class1 = repo_root().join("class1.AB");
    let testdb = repo_root().join("TestDB.ab");

    // 1. `abrial check class1.AB --json`
    let out = Command::new(abrial_bin())
        .args(["check", class1.to_str().unwrap(), "--json"])
        .output()
        .expect("failed to run abrial check");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("\"ok\":true"), "stdout: {stdout}");
    assert!(stdout.contains("\"links_loaded\":16"), "stdout: {stdout}");

    // 2. `abrial check TestDB.ab` succeeds in default v3.0 mode
    let out_v3 = Command::new(abrial_bin())
        .args(["check", testdb.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out_v3.status.success());

    // 3. `abrial --strict-v16 check TestDB.ab` fails cleanly
    let out_v16 = Command::new(abrial_bin())
        .args(["--strict-v16", "check", testdb.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!out_v16.status.success());

    // 4. `abrial query class1.AB "ISA(Sub, List)" --json`
    let q_out = Command::new(abrial_bin())
        .args([
            "query",
            class1.to_str().unwrap(),
            "ISA(Sub, List)",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(q_out.status.success());
    let q_str = String::from_utf8(q_out.stdout).unwrap();
    for expected in ["\"N\"", "\"V\"", "\"Adj\"", "\"Adv\"", "\"Int\""] {
        assert!(q_str.contains(expected), "missing {expected} in {q_str}");
    }

    // 5. `abrial inspect class1.AB --stats --json`
    let ins = Command::new(abrial_bin())
        .args(["inspect", class1.to_str().unwrap(), "--stats", "--json"])
        .output()
        .unwrap();
    assert!(ins.status.success());
    let ins_str = String::from_utf8(ins.stdout).unwrap();
    assert!(ins_str.contains("\"user_links\":16"), "stdout: {ins_str}");

    // 6. `abrial macro class1.AB "<#FORCLASSES><#NAME><#BREAK>,<#/>" --json`
    let mac = Command::new(abrial_bin())
        .args([
            "macro",
            class1.to_str().unwrap(),
            "<#FORCLASSES><#NAME><#BREAK>,<#/>",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        mac.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&mac.stderr)
    );
    let mac_str = String::from_utf8(mac.stdout).unwrap();
    assert!(mac_str.contains("\"ok\":true"), "stdout: {mac_str}");
    assert!(mac_str.contains("List"), "stdout: {mac_str}");

    // 7. `abrial explain class1.AB "ISA(Sub, List)" --analyze --json`
    let exp = Command::new(abrial_bin())
        .args([
            "explain",
            class1.to_str().unwrap(),
            "ISA(Sub, List)",
            "--analyze",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        exp.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&exp.stderr)
    );
    let exp_str = String::from_utf8(exp.stdout).unwrap();
    assert!(
        exp_str.contains("\"relation\":\"ISA\""),
        "stdout: {exp_str}"
    );
    assert!(exp_str.contains("\"analyzed\":true"), "stdout: {exp_str}");

    // 8. `abrial analyze` and `abrial test` on a temporary v3.5 DDL file
    let tmp_ab = std::env::temp_dir().join(format!("abrial_cli_9b_{}.ab", std::process::id()));
    std::fs::write(
        &tmp_ab,
        r#"
Account:CLASS()
Balance:LINK(Acc:&Account, Amount:[INT])
RuleTransfer:RULE(
  PRIORITY=10,
  REQUIRE(GT(Amt, 0)),
  ENSURE(GE(Bf, 0));
  Transfer(From, To, Amt), Balance(From, Bf), Balance(To, Bt) =>
    INT(nf, 0), ADD(nf, Bf), SUB(nf, Amt), LET(Bf, nf),
    INT(nt, 0), ADD(nt, Bt), ADD(nt, Amt), LET(Bt, nt)
)
Alice:Account
Bob:Account
Balance(Alice, 100)
Balance(Bob, 50)
TestOk:TEST(EVENT(Transfer(Alice, Bob, 25)), EXPECT(Balance(Alice, 75)))
TestBad:TEST(EVENT(Transfer(Alice, Bob, 500)), EXPECT_ROLLBACK)
"#,
    )
    .unwrap();

    let ana = Command::new(abrial_bin())
        .args([
            "analyze",
            tmp_ab.to_str().unwrap(),
            "--impact=Balance",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        ana.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&ana.stderr)
    );
    let ana_str = String::from_utf8(ana.stdout).unwrap();
    assert!(ana_str.contains("\"stratified\":true"), "stdout: {ana_str}");
    assert!(ana_str.contains("RuleTransfer"), "stdout: {ana_str}");

    let tst = Command::new(abrial_bin())
        .args(["test", tmp_ab.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(
        tst.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&tst.stderr)
    );
    let tst_str = String::from_utf8(tst.stdout).unwrap();
    assert!(tst_str.contains("\"total\":2"), "stdout: {tst_str}");
    assert!(tst_str.contains("\"passed\":2"), "stdout: {tst_str}");
    let _ = std::fs::remove_file(&tmp_ab);
}

fn lsp_frame(json: &str) -> String {
    format!("Content-Length: {}\r\n\r\n{}", json.len(), json)
}

#[test]
fn cli_ukif_roundtrip_and_lsp_stdio_session() {
    use std::io::Write;
    use std::process::Stdio;

    let tmp_ab = std::env::temp_dir().join(format!("abrial_s9c_{}.ab", std::process::id()));
    let tmp_ukif =
        std::env::temp_dir().join(format!("abrial_s9c_{}.ukif.json", std::process::id()));
    let sample = r#"
Account:CLASS()
Balance:LINK(Acc:Account, Val:[INT])
Fee:PRIMITIVE(IN=(Amt:INT), OUT=Res:INT, EXPR="round(Amt * 0.1)", DOC="10% fee")
Alice:Account
Balance(Alice, 200)
"#;
    std::fs::write(&tmp_ab, sample).unwrap();

    // 1. `abrial ukif export` -> valid UKIF v1.0 JSON
    let exp = Command::new(abrial_bin())
        .args(["ukif", "export", tmp_ab.to_str().unwrap()])
        .output()
        .expect("run ukif export");
    assert!(
        exp.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&exp.stderr)
    );
    let ukif_out = String::from_utf8(exp.stdout).unwrap();
    assert!(ukif_out.contains("\"ukif_version\":\"1.0\""));
    assert!(ukif_out.contains("\"Fee\""));
    std::fs::write(&tmp_ukif, &ukif_out).unwrap();

    // 2. `abrial ukif import --json` -> checksum verified
    let imp = Command::new(abrial_bin())
        .args(["ukif", "import", tmp_ukif.to_str().unwrap(), "--json"])
        .output()
        .expect("run ukif import");
    assert!(
        imp.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&imp.stderr)
    );
    let imp_out = String::from_utf8(imp.stdout).unwrap();
    assert!(
        imp_out.contains("\"checksum_verified\":true"),
        "imp_out: {imp_out}"
    );
    assert!(
        imp_out.contains("\"custom_primitives_imported\":1"),
        "imp_out: {imp_out}"
    );

    // 3. `abrial lsp` end-to-end JSON-RPC 2.0 over stdio
    let mut child = Command::new(abrial_bin())
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn abrial lsp");

    let doc_text = "Account:CLASS()\\nBalance:LINK(Acc:Account, Val:[INT])\\nFee:PRIMITIVE(IN=(Amt:INT), OUT=Res:INT, EXPR=\\\"Amt + 1\\\")\\nAlice:Account\\nBalance(Alice, 100)\\n";
    let mut input = String::new();
    input.push_str(&lsp_frame(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}"#,
    ));
    input.push_str(&lsp_frame(&format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":"file:///test.ab","languageId":"abrial","version":1,"text":"{doc_text}"}}}}}}"#
    )));
    // Hover on `Balance` at line 4, col 2
    input.push_str(&lsp_frame(
        r#"{"jsonrpc":"2.0","id":2,"method":"textDocument/hover","params":{"textDocument":{"uri":"file:///test.ab"},"position":{"line":4,"character":2}}}"#,
    ));
    // Context-aware completion inside `Balance(` at line 4, col 9
    input.push_str(&lsp_frame(
        r#"{"jsonrpc":"2.0","id":3,"method":"textDocument/completion","params":{"textDocument":{"uri":"file:///test.ab"},"position":{"line":4,"character":9}}}"#,
    ));
    // Go-to-definition of `Balance` from line 4 -> line 1
    input.push_str(&lsp_frame(
        r#"{"jsonrpc":"2.0","id":4,"method":"textDocument/definition","params":{"textDocument":{"uri":"file:///test.ab"},"position":{"line":4,"character":2}}}"#,
    ));
    // Document outline symbols
    input.push_str(&lsp_frame(
        r#"{"jsonrpc":"2.0","id":5,"method":"textDocument/documentSymbol","params":{"textDocument":{"uri":"file:///test.ab"}}}"#,
    ));
    // Syntax error diagnostic via didChange
    input.push_str(&lsp_frame(
        r#"{"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":"file:///test.ab","version":2},"contentChanges":[{"text":"Broken:LINK("}]}}"#,
    ));
    input.push_str(&lsp_frame(
        r#"{"jsonrpc":"2.0","id":6,"method":"shutdown","params":null}"#,
    ));
    input.push_str(&lsp_frame(
        r#"{"jsonrpc":"2.0","method":"exit","params":null}"#,
    ));

    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let out = child.wait_with_output().expect("wait lsp");
    assert!(
        out.status.success(),
        "lsp stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lsp_stdout = String::from_utf8(out.stdout).unwrap();

    assert!(
        lsp_stdout.contains("\"hoverProvider\":true"),
        "init: {lsp_stdout}"
    );
    assert!(
        lsp_stdout.contains("\"diagnostics\":[]"),
        "clean open: {lsp_stdout}"
    );
    assert!(
        lsp_stdout.contains("REAL LINK `Balance`"),
        "hover: {lsp_stdout}"
    );
    assert!(
        lsp_stdout.contains("\"Acc=\""),
        "role completion: {lsp_stdout}"
    );
    assert!(
        lsp_stdout.contains("\"line\":1,\"character\":0"),
        "goto def: {lsp_stdout}"
    );
    assert!(
        lsp_stdout.contains("\"name\":\"Fee\""),
        "doc symbols: {lsp_stdout}"
    );
    assert!(
        lsp_stdout.contains("abrial-parser"),
        "syntax diagnostic: {lsp_stdout}"
    );

    let _ = std::fs::remove_file(&tmp_ab);
    let _ = std::fs::remove_file(&tmp_ukif);
}

#[test]
fn cli_matrix_check_reversibility_and_invariants() {
    let tmp_ab = std::env::temp_dir().join(format!("abrial_matrix_10_{}.ab", std::process::id()));
    std::fs::write(
        &tmp_ab,
        r#"
Component:CLASS()
A:Component
B:Component
C:Component
StepFlow:LINK(From:{&Component}, To:{&Component}, Action:[STR], Role:[STR], Version:[STR], Status:[STR])
SourceAnchor:LINK(From:{&Component}, To:{&Component}, File:[STR], Anchor:[STR], Version:[STR], Hash:[STR])
ReachesVia:LINK(From(X):{&Component}, To(Y):{&Component})
StepFlow(A, B, "forward", "R1", "v2", "measured_pass")
StepFlow(B, C, "save", "R1", "v2", "human_verified")
SourceAnchor(A, B, "api.php", "forward()", "v2", "h1")
SourceAnchor(B, C, "db.py", "save()", "v2", "h2")
ReachesVia(X, Y) :- StepFlow(X, Y, A, R, V, S).
ReachesVia(X, Z) :- StepFlow(X, Y, A, R, V, S), ReachesVia(Y, Z).
"#,
    )
    .unwrap();

    let out = Command::new(abrial_bin())
        .args([
            "matrix",
            "check",
            tmp_ab.to_str().unwrap(),
            "--row-class=Component",
            "--col-class=Component",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "matrix check stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("\"all_ok\":true"), "stdout: {stdout}");
    assert!(
        stdout.contains("\"reversible_ok\":true"),
        "stdout: {stdout}"
    );
    assert!(stdout.contains("\"derived_count\":"), "stdout: {stdout}");

    let _ = std::fs::remove_file(&tmp_ab);
}

#[test]
fn cli_stage11_trust_ed25519_and_explain_levels() {
    // 1. Keygen (RFC 8032 test vector 1 seed)
    let kg = Command::new(abrial_bin())
        .args([
            "trust",
            "keygen",
            "--seed-hex=9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(kg.status.success());
    let kg_out = String::from_utf8(kg.stdout).unwrap();
    assert!(kg_out.contains("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a"));

    // 2. Sign & Verify
    let sg = Command::new(abrial_bin())
        .args([
            "trust",
            "sign",
            "--seed-hex=9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60",
            "--message=",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(sg.status.success());
    let sg_out = String::from_utf8(sg.stdout).unwrap();
    let expected_sig = "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b";
    assert!(sg_out.contains(expected_sig), "sg_out: {sg_out}");

    let vr = Command::new(abrial_bin())
        .args([
            "trust",
            "verify",
            "--pubkey=d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a",
            "--message=",
            &format!("--sig={expected_sig}"),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(vr.status.success());
    assert!(String::from_utf8(vr.stdout)
        .unwrap()
        .contains("\"valid\":true"));

    // 3. explain-levels -> export Auditor bundle -> verify-bundle -> tamper -> verify-bundle fails!
    let tmp_ab = std::env::temp_dir().join(format!("abrial_s11_{}.ab", std::process::id()));
    let tmp_bundle =
        std::env::temp_dir().join(format!("abrial_s11_{}.bundle.json", std::process::id()));
    std::fs::write(
        &tmp_ab,
        "Account:CLASS()\nBalance:LINK(A:&Account, V:[INT])\nRuleNonNeg:RULE(Balance(A, V) => GE(V, 0))\nRuleTransfer:RULE(Transfer(F, T, Amt), Balance(F, Bf), Balance(T, Bt) => INT(nf, 0), ADD(nf, Bf), SUB(nf, Amt), LET(Bf, nf), INT(nt, 0), ADD(nt, Bt), ADD(nt, Amt), LET(Bt, nt))\nAlice:Account\nBob:Account\nBalance(Alice, 100)\nBalance(Bob, 50)\n",
    )
    .unwrap();

    let ex = Command::new(abrial_bin())
        .args([
            "explain-levels",
            tmp_ab.to_str().unwrap(),
            "--why-not=Transfer(Alice, Bob, 500)",
            "--event",
            "--locale=ru",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        ex.status.success(),
        "explain-levels stderr: {}",
        String::from_utf8_lossy(&ex.stderr)
    );
    let bundle_json = String::from_utf8(ex.stdout).unwrap();
    assert!(bundle_json.contains("\"REJECTED_ROLLBACK\""));
    std::fs::write(&tmp_bundle, &bundle_json).unwrap();

    let vb = Command::new(abrial_bin())
        .args([
            "trust",
            "verify-bundle",
            tmp_bundle.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        vb.status.success(),
        "verify-bundle failed: {}",
        String::from_utf8_lossy(&vb.stderr)
    );
    assert!(String::from_utf8(vb.stdout)
        .unwrap()
        .contains("\"valid\":true"));

    // Tamper bundle -> must exit non-zero!
    std::fs::write(
        &tmp_bundle,
        bundle_json.replace("REJECTED_ROLLBACK", "APPROVED_FAKE"),
    )
    .unwrap();
    let vb_bad = Command::new(abrial_bin())
        .args([
            "trust",
            "verify-bundle",
            tmp_bundle.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(!vb_bad.status.success());

    let _ = std::fs::remove_file(&tmp_ab);
    let _ = std::fs::remove_file(&tmp_bundle);
}

#[test]
fn cli_stage13_docs_and_dataflow() {
    let tmp_ab = std::env::temp_dir().join(format!("abrial_s13_{}.ab", std::process::id()));
    let tmp_html = std::env::temp_dir().join(format!("abrial_s13_{}.html", std::process::id()));
    std::fs::write(
        &tmp_ab,
        "Account:CLASS()\nBalance:LINK(A:&Account, V:[INT])\nRuleNonNeg:RULE(PRIORITY=5; Balance(A, V) => GE(V, 0))\nAlice:Account\nBalance(Alice, 100)\n",
    )
    .unwrap();

    // 1. abrial dataflow --json
    let df = Command::new(abrial_bin())
        .args([
            "dataflow",
            tmp_ab.to_str().unwrap(),
            "--rule=RuleNonNeg",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        df.status.success(),
        "dataflow stderr: {}",
        String::from_utf8_lossy(&df.stderr)
    );
    let df_out = String::from_utf8(df.stdout).unwrap();
    assert!(df_out.contains("\"RuleNonNeg\""), "df_out: {df_out}");
    assert!(df_out.contains("flowchart LR"), "df_out: {df_out}");

    // 2. abrial docs --format=html --out=...
    let d_html = Command::new(abrial_bin())
        .args([
            "docs",
            tmp_ab.to_str().unwrap(),
            "--format=html",
            "--locale=en",
            &format!("--out={}", tmp_html.display()),
        ])
        .output()
        .unwrap();
    assert!(
        d_html.status.success(),
        "docs html stderr: {}",
        String::from_utf8_lossy(&d_html.stderr)
    );
    let html_content = std::fs::read_to_string(&tmp_html).unwrap();
    assert!(html_content.starts_with("<!doctype html>"));
    assert!(html_content.contains("RuleNonNeg"));

    // 3. abrial docs --format=json signed with RFC 8032 seed
    let d_json = Command::new(abrial_bin())
        .args([
            "docs",
            tmp_ab.to_str().unwrap(),
            "--format=json",
            "--seed-hex=9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60",
            "--signer=cli_bot",
        ])
        .output()
        .unwrap();
    assert!(d_json.status.success());
    let json_out = String::from_utf8(d_json.stdout).unwrap();
    assert!(json_out.contains("\"signature_hex\":\""));
    assert!(json_out.contains("\"doc_sha256\":\""));

    let _ = std::fs::remove_file(&tmp_ab);
    let _ = std::fs::remove_file(&tmp_html);
}

#[test]
fn cli_stage14a_mcp_stdio_session() {
    use std::io::Write;
    use std::process::Stdio;
    let tmp_ab = std::env::temp_dir().join(format!("abrial_s14a_mcp_{}.ab", std::process::id()));
    std::fs::write(
        &tmp_ab,
        "Account:CLASS()\nBalance:LINK(A:&Account, V:[INT])\nAlice:Account\nBalance(Alice, 250)\n",
    )
    .unwrap();

    let mut child = Command::new(abrial_bin())
        .args(["mcp", tmp_ab.to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn abrial mcp");

    let input = concat!(
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2024-11-05\"}}\n",
        "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\"}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"abrial_query\",\"arguments\":{\"expr\":\"Balance(Alice, V)\"}}}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{\"name\":\"abrial_dialog4_plant\",\"arguments\":{\"row_label\":\"Bob\",\"col_label\":\"Balance\",\"candidate_ddl\":\"Bob:Account\\nBalance(Bob, 75)\"}}}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"tools/call\",\"params\":{\"name\":\"accept_canon\",\"arguments\":{}}}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":6,\"method\":\"resources/read\",\"params\":{\"uri\":\"abrial://stats\"}}\n"
    );

    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let out = child.wait_with_output().expect("wait abrial mcp");
    assert!(
        out.status.success(),
        "abrial mcp stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<&str> = stdout.lines().filter(|l| !l.trim().is_empty()).collect();
    assert_eq!(
        lines.len(),
        6,
        "expected 6 JSON-RPC responses, got: {stdout}"
    );
    assert!(lines[0].contains("abrial-mcp"));
    assert!(lines[1].contains("abrial_dialog4_plant"));
    assert!(lines[2].contains("250"));
    assert!(lines[3].contains("\"dry_run_ok\":true"));
    assert!(lines[4].contains("MACHINE_CANNOT_APPROVE_CANON"));
    assert!(lines[5].contains("abrial://stats"));

    let _ = std::fs::remove_file(&tmp_ab);
}

#[test]
fn cli_stage14b_export_sql_sqlite_and_postgres() {
    let tmp_ab = std::env::temp_dir().join(format!("abrial_s14b_{}.ab", std::process::id()));
    let tmp_sql = std::env::temp_dir().join(format!("abrial_s14b_{}.sql", std::process::id()));
    std::fs::write(
        &tmp_ab,
        "Account:CLASS()\nBalance:LINK(A:&Account, V:[INT])\nAlice:Account\nBalance(Alice, 120)\n",
    )
    .unwrap();

    let out_sq = Command::new(abrial_bin())
        .args([
            "export-sql",
            tmp_ab.to_str().unwrap(),
            "--dialect=sqlite",
            &format!("--out={}", tmp_sql.display()),
        ])
        .output()
        .unwrap();
    assert!(
        out_sq.status.success(),
        "export-sql sqlite stderr: {}",
        String::from_utf8_lossy(&out_sq.stderr)
    );
    let sq = std::fs::read_to_string(&tmp_sql).unwrap();
    assert!(sq.contains("PRAGMA journal_mode = WAL;"));
    assert!(sq.contains("Balance"));

    let out_pg = Command::new(abrial_bin())
        .args([
            "export-sql",
            tmp_ab.to_str().unwrap(),
            "--dialect=postgres",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(out_pg.status.success());
    let pg_stdout = String::from_utf8(out_pg.stdout).unwrap();
    assert!(pg_stdout.contains("\"dialect\":\"postgres\""));
    assert!(pg_stdout.contains("JSONB"));

    let _ = std::fs::remove_file(&tmp_ab);
    let _ = std::fs::remove_file(&tmp_sql);
}

#[test]
fn cli_stage14c_ingest_and_cartridge() {
    let pid = std::process::id();
    let doc_v1 = std::env::temp_dir().join(format!("abrial_s14c_spec_{pid}.md"));
    let kb_ab = std::env::temp_dir().join(format!("abrial_s14c_kb_{pid}.ab"));
    let pack_file = std::env::temp_dir().join(format!("abrial_s14c_{pid}.cartridge.json"));
    let bad_pack_file = std::env::temp_dir().join(format!("abrial_s14c_bad_{pid}.cartridge.json"));

    std::fs::write(
        &doc_v1,
        "# Auth Flow\nService calls `Token_Validator` and verifies `REQ-12`.\n",
    )
    .unwrap();

    // 1. Ingest v1 direct and persist .ab
    let ing1 = Command::new(abrial_bin())
        .args([
            "ingest",
            doc_v1.to_str().unwrap(),
            "--mode=direct",
            "--version=v1",
            &format!("--out={}", kb_ab.display()),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        ing1.status.success(),
        "ingest v1 stderr: {}",
        String::from_utf8_lossy(&ing1.stderr)
    );
    let ing1_out = String::from_utf8(ing1.stdout).unwrap();
    assert!(ing1_out.contains("\"detected_format\":\"markdown\""));
    assert!(ing1_out.contains("\"changed_anchors_count\":0"));

    // 2. Modify same doc & re-ingest into saved .ab in safe L2 mode -> drift detected!
    std::fs::write(
        &doc_v1,
        "# Auth Flow\nUpdated service requires `Token_Validator`, `REQ-12`, and `REQ-99`.\n",
    )
    .unwrap();
    let ing2 = Command::new(abrial_bin())
        .args([
            "ingest",
            doc_v1.to_str().unwrap(),
            &format!("--into={}", kb_ab.display()),
            "--mode=l2",
            "--version=v2",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        ing2.status.success(),
        "ingest v2 stderr: {}",
        String::from_utf8_lossy(&ing2.stderr)
    );
    let ing2_out = String::from_utf8(ing2.stdout).unwrap();
    assert!(
        ing2_out.contains("\"changed_anchors_count\":1"),
        "expected drift: {ing2_out}"
    );

    // 3. Export signed cartridge pack & verify -> valid; tamper -> verify fails!
    let exp = Command::new(abrial_bin())
        .args([
            "cartridge",
            "export",
            kb_ab.to_str().unwrap(),
            "--id=cli-spec-pack",
            "--name=CLI Spec Pack",
            "--domain=architecture",
            "--signer=cli_steward",
            "--passphrase=cli-secret",
            &format!("--out={}", pack_file.display()),
        ])
        .output()
        .unwrap();
    assert!(
        exp.status.success(),
        "cartridge export stderr: {}",
        String::from_utf8_lossy(&exp.stderr)
    );

    let ver = Command::new(abrial_bin())
        .args(["cartridge", "verify", pack_file.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(
        ver.status.success(),
        "cartridge verify stderr: {}",
        String::from_utf8_lossy(&ver.stderr)
    );
    let ver_out = String::from_utf8(ver.stdout).unwrap();
    assert!(ver_out.contains("\"valid\":true"));
    assert!(ver_out.contains("\"ed25519_verified\":true"));

    let pack_raw = std::fs::read_to_string(&pack_file).unwrap();
    std::fs::write(
        &bad_pack_file,
        pack_raw.replace("CLI Spec Pack", "Tampered Spec Pack"),
    )
    .unwrap();
    let bad_ver = Command::new(abrial_bin())
        .args(["cartridge", "verify", bad_pack_file.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!bad_ver.status.success(), "tampered pack must fail verify");

    let _ = std::fs::remove_file(&doc_v1);
    let _ = std::fs::remove_file(&kb_ab);
    let _ = std::fs::remove_file(&pack_file);
    let _ = std::fs::remove_file(&bad_pack_file);
}

#[test]
fn cli_stage15_code_grep_and_scan() {
    let pid = std::process::id();
    let kt_file = std::env::temp_dir().join(format!("OrdersController_{pid}.kt"));
    let out_ab = std::env::temp_dir().join(format!("abrial_s15_{pid}.ab"));
    std::fs::write(
        &kt_file,
        "package demo\n/** Javadoc @GetMapping(\"/fake\") */\n@RestController\nclass OrdersController {\n  @PostMapping(\"/api/v1/orders\")\n  fun createOrder(id: String) {\n    kafkaTemplate.send(\"orders.created\", id)\n  }\n}\n",
    )
    .unwrap();

    // Stage 1: abrial code grep
    let g = Command::new(abrial_bin())
        .args([
            "code",
            "grep",
            "@GetMapping|@PostMapping",
            kt_file.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        g.status.success(),
        "code grep stderr: {}",
        String::from_utf8_lossy(&g.stderr)
    );
    let g_out = String::from_utf8(g.stdout).unwrap();
    assert!(
        g_out.contains("\"false_positive_comment_hits\":1"),
        "g_out: {g_out}"
    );
    assert!(g_out.contains("class OrdersController"), "g_out: {g_out}");

    // Stage 2 + 3: abrial code scan --mode=direct --out=...
    let s = Command::new(abrial_bin())
        .args([
            "code",
            "scan",
            kt_file.to_str().unwrap(),
            "--mode=direct",
            &format!("--out={}", out_ab.display()),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        s.status.success(),
        "code scan stderr: {}",
        String::from_utf8_lossy(&s.stderr)
    );
    let s_out = String::from_utf8(s.stdout).unwrap();
    assert!(
        s_out.contains("\"stage2_confirmed_matches\":2"),
        "s_out: {s_out}"
    );
    assert!(
        s_out.contains("\"rejected_false_positives\":2"),
        "s_out: {s_out}"
    );
    assert!(s_out.contains("/api/v1/orders"), "s_out: {s_out}");
    let exported = std::fs::read_to_string(&out_ab).unwrap();
    assert!(exported.contains("CodeExposesApi"));
    assert!(exported.contains("CodeProducesTopic"));
    assert!(
        !exported.contains("/fake"),
        "Javadoc FP leaked into DDL: {exported}"
    );

    let _ = std::fs::remove_file(&kt_file);
    let _ = std::fs::remove_file(&out_ab);
}

#[test]
fn cli_stage16_pipeline_list_and_run() {
    let pid = std::process::id();
    let out_md = std::env::temp_dir().join(format!("abrial_s16_{pid}.md"));
    let out_html = std::env::temp_dir().join(format!("abrial_s16_{pid}.html"));

    let lst = Command::new(abrial_bin())
        .args(["pipeline", "list", "--json"])
        .output()
        .unwrap();
    assert!(lst.status.success());
    let lst_out = String::from_utf8(lst.stdout).unwrap();
    assert!(lst_out.contains("\"count\":7"));
    assert!(lst_out.contains("ecom-4stage-rest-kafka"));
    assert!(lst_out.contains("formal-paper-lean4-audit"));
    assert!(lst_out.contains("clinical-medicine-4stage-audit"));

    let run = Command::new(abrial_bin())
        .args([
            "pipeline",
            "run",
            "ecom-4stage-rest-kafka",
            &format!("--out-md={}", out_md.display()),
            &format!("--out-html={}", out_html.display()),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "pipeline run stderr: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    let run_out = String::from_utf8(run.stdout).unwrap();
    assert!(run_out.contains("\"all_ok\":true"), "run_out: {run_out}");
    let md = std::fs::read_to_string(&out_md).unwrap();
    assert!(md.contains("E-com 4-Stage Pipeline"));
    let html = std::fs::read_to_string(&out_html).unwrap();
    assert!(html.contains("<!doctype html>"));

    let _ = std::fs::remove_file(&out_md);
    let _ = std::fs::remove_file(&out_html);
}

#[test]
fn cli_stage17_formal_audit_and_lean4_export() {
    let pid = std::process::id();
    let paper_ab = std::env::temp_dir().join(format!("abrial_s17_{pid}.ab"));
    let out_lean = std::env::temp_dir().join(format!("abrial_s17_{pid}.lean"));
    let out_yaml = std::env::temp_dir().join(format!("abrial_s17_{pid}.yaml"));

    std::fs::write(
        &paper_ab,
        r#"PaperClaim:CLASS()
FormalClaim:CLASS()
L_Base:PaperClaim
L_Mega:PaperClaim
Thm_Main:PaperClaim
Claim_Mega:FormalClaim
PaperDep:LINK(A:{&PaperClaim}, B:{&PaperClaim}, Status:[STR])
PaperDependsOn:LINK(A(X):{&PaperClaim}, B(Y):{&PaperClaim})
PaperDependsOn(X, Y) :- PaperDep(X, Y, S).
PaperDependsOn(X, Z) :- PaperDep(X, Y, S), PaperDependsOn(Y, Z).
FormalFaithfulness:LINK(C:{&FormalClaim}, F:[STR], A:[STR], Auth:[STR], Aud:[STR], V:[STR], N:[STR])
PaperDep(Thm_Main, L_Base, "human_verified")
PaperDep(Thm_Main, L_Mega, "megatheorem")
FormalFaithfulness(Claim_Mega, "paper.pdf", "thm-2", "ai_bot", "prof_elena", "dropped_condition", "Omitted compactness hypothesis")
"#,
    )
    .unwrap();

    let aud = Command::new(abrial_bin())
        .args([
            "formal",
            "audit",
            paper_ab.to_str().unwrap(),
            "--expr=PaperDependsOn(Thm_Main, B)",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        aud.status.success(),
        "formal audit stderr: {}",
        String::from_utf8_lossy(&aud.stderr)
    );
    let aud_out = String::from_utf8(aud.stdout).unwrap();
    assert!(
        aud_out.contains("KERNEL_VALID_WITH_AXIOMS"),
        "aud_out: {aud_out}"
    );
    assert!(
        aud_out.contains("PARTIAL_OR_DISCREPANCY"),
        "aud_out: {aud_out}"
    );

    let exp = Command::new(abrial_bin())
        .args([
            "formal",
            "export-lean4",
            paper_ab.to_str().unwrap(),
            &format!("--out-lean={}", out_lean.display()),
            &format!("--out-yaml={}", out_yaml.display()),
            "--signer=prof_elena",
            "--passphrase=cli-lean-secret",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        exp.status.success(),
        "export-lean4 stderr: {}",
        String::from_utf8_lossy(&exp.stderr)
    );
    let exp_out = String::from_utf8(exp.stdout).unwrap();
    assert!(exp_out.contains("\"no_sorry\":true"), "exp_out: {exp_out}");
    assert!(exp_out.contains("\"signature_hex\":"), "exp_out: {exp_out}");

    let lean_txt = std::fs::read_to_string(&out_lean).unwrap();
    assert!(lean_txt.contains("theorem abrial_export_well_formed : True := trivial"));
    assert!(lean_txt.contains("axiom megatheorem_"));
    assert!(!lean_txt.contains("sorry"));

    let yaml_txt = std::fs::read_to_string(&out_yaml).unwrap();
    assert!(yaml_txt.contains("schema: abrial-formalization-v1"));
    assert!(yaml_txt.contains("dropped_condition"));

    let _ = std::fs::remove_file(&paper_ab);
    let _ = std::fs::remove_file(&out_lean);
    let _ = std::fs::remove_file(&out_yaml);
}

#[test]
fn cli_stage18_a2ui_catalogs_render_and_validate() {
    let pid = std::process::id();
    let sample_ab = std::env::temp_dir().join(format!("abrial_s18_{pid}.ab"));
    let out_a2ui = std::env::temp_dir().join(format!("abrial_s18_{pid}.a2ui.json"));
    let bad_a2ui = std::env::temp_dir().join(format!("abrial_s18_bad_{pid}.a2ui.json"));

    std::fs::write(
        &sample_ab,
        "Claim:CLASS()\nThm1:Claim\nAx1:Claim\nDep:LINK(A:{&Claim}, B:{&Claim}, Status:[STR])\nDep(Thm1, Ax1, \"megatheorem\")\n",
    )
    .unwrap();

    // 1. abrial a2ui catalogs --json
    let cat = Command::new(abrial_bin())
        .args(["a2ui", "catalogs", "--json"])
        .output()
        .unwrap();
    assert!(cat.status.success());
    let cat_out = String::from_utf8(cat.stdout).unwrap();
    assert!(cat_out.contains("\"count\":2"), "cat_out: {cat_out}");
    assert!(cat_out.contains("application/a2ui+json"));

    // 2. abrial a2ui render --surface=formal_audit --out=... --json
    let rnd = Command::new(abrial_bin())
        .args([
            "a2ui",
            "render",
            sample_ab.to_str().unwrap(),
            "--surface=formal_audit",
            "--signer=abrial_cli",
            "--passphrase=a2ui-secret",
            &format!("--out={}", out_a2ui.display()),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        rnd.status.success(),
        "a2ui render stderr: {}",
        String::from_utf8_lossy(&rnd.stderr)
    );
    let rnd_out = String::from_utf8(rnd.stdout).unwrap();
    assert!(rnd_out.contains("\"protocolVersion\":\"1.0\""));
    assert!(rnd_out.contains("\"signatureHex\":"));

    // 3. abrial a2ui validate (valid file passes; malicious agent attack fails non-zero!)
    let ok_val = Command::new(abrial_bin())
        .args(["a2ui", "validate", out_a2ui.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(
        ok_val.status.success(),
        "a2ui validate stderr: {}",
        String::from_utf8_lossy(&ok_val.stderr)
    );
    assert!(String::from_utf8(ok_val.stdout)
        .unwrap()
        .contains("\"valid\":true"));

    std::fs::write(
        &bad_a2ui,
        r#"[{"version":"1.0","callRendererFunction":{"surfaceId":"s1","callId":"x","name":"abrial.acceptL3Canon","arguments":{"cell_id":"c-0001"}}}]"#,
    )
    .unwrap();
    let bad_val = Command::new(abrial_bin())
        .args([
            "a2ui",
            "validate",
            bad_a2ui.to_str().unwrap(),
            "--caller=agent",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        !bad_val.status.success(),
        "malicious agent call must fail validation"
    );
    assert!(String::from_utf8(bad_val.stdout)
        .unwrap()
        .contains("INVALID_FUNCTION_CALL"));

    let _ = std::fs::remove_file(&sample_ab);
    let _ = std::fs::remove_file(&out_a2ui);
    let _ = std::fs::remove_file(&bad_a2ui);
}
