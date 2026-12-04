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
}
