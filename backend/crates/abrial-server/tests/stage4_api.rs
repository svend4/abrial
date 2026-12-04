use abrial_core::{parse_json, JsonValue};
use abrial_server::{spawn_server, ServerConfig};
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn json_req(
    addr: SocketAddr,
    method: &str,
    path: &str,
    body: Option<&str>,
    extra_headers: &[(&str, &str)],
) -> (u16, JsonValue) {
    let mut stream = TcpStream::connect(addr).expect("connect to test server");
    let body_bytes = body.map(str::as_bytes).unwrap_or(&[]);
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\n\
         Host: 127.0.0.1\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n",
        body_bytes.len()
    );
    if body.is_some() {
        req.push_str("Content-Type: application/json\r\n");
    }
    for (k, v) in extra_headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).unwrap();
    if !body_bytes.is_empty() {
        stream.write_all(body_bytes).unwrap();
    }
    stream.flush().unwrap();

    let mut raw = String::new();
    stream.read_to_string(&mut raw).unwrap();
    let (head, resp_body) = raw.split_once("\r\n\r\n").expect("valid HTTP response");
    let status: u16 = head
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let parsed = parse_json(resp_body)
        .unwrap_or_else(|e| panic!("invalid JSON ({status}): {e}\n{resp_body}"));
    (status, parsed)
}

fn unique_temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("abrial_s4_{tag}_{}_{nanos}", std::process::id()))
}

#[test]
fn list_move_revision_diff_restore_and_ego_graph_api_end_to_end() {
    let data_dir = unique_temp_dir("api");

    // Phase 1: Create playlist KB, reorder LIST via /list/move, diff, restore, and undo restore
    {
        let srv = spawn_server(ServerConfig {
            host: "127.0.0.1".to_string(),
            port: 0,
            load_demos: true,
            roget_path: None,
            data_dir: Some(data_dir.clone()),
            ..Default::default()
        })
        .expect("spawn server phase 1");

        let (st, _) = json_req(
            srv.addr,
            "POST",
            "/api/v1/kb",
            Some(
                r#"{"name":"Playlist","preset":"empty","ddl":"Playlist:CLASS()\nTrack:CLASS()\nContains:LINK(Pl:(&Playlist),Item:(&Track))\nMix:Playlist\nT1:Track\nT2:Track\nT3:Track\nContains(Mix, T1)\nContains(Mix, T2)\nContains(Mix, T3)\nNICKNAME(CLASS:CLASS,\"MyList\")"}"#,
            ),
            &[],
        );
        assert_eq!(st, 201);

        // Inspect metadata + find Mix object_id & T3 fact_id from facts endpoint
        let (st, detail) = json_req(srv.addr, "GET", "/api/v1/kb/playlist", None, &[]);
        assert_eq!(st, 200);
        let meta = detail.get("metadata").and_then(|v| v.as_array()).unwrap();
        assert_eq!(meta.len(), 1);
        assert_eq!(meta[0].get("text").and_then(|v| v.as_str()), Some("MyList"));

        let (st, facts_resp) = json_req(srv.addr, "GET", "/api/v1/kb/playlist/facts", None, &[]);
        assert_eq!(st, 200);
        let facts = facts_resp.get("facts").and_then(|v| v.as_array()).unwrap();
        let contains_facts: Vec<&JsonValue> = facts
            .iter()
            .filter(|f| f.get("relation").and_then(|v| v.as_str()) == Some("Contains"))
            .collect();
        assert_eq!(contains_facts.len(), 3);
        let mix_oid = contains_facts[0].get("args").unwrap().as_array().unwrap()[0]
            .get("object_id")
            .unwrap()
            .as_u64()
            .unwrap();
        let fid_t3 = contains_facts[2].get("id").unwrap().as_u64().unwrap();

        // Reorder T3 to position 0 via POST /list/move -> rev becomes 2
        let move_body = format!(
            r#"{{"link_name":"Contains","aspect_name":"Pl","object_id":{mix_oid},"fact_id":{fid_t3},"new_pos":0}}"#
        );
        let (st, mv) = json_req(
            srv.addr,
            "POST",
            "/api/v1/kb/playlist/list/move",
            Some(&move_body),
            &[("If-Match", "\"1\"")],
        );
        assert_eq!(st, 200);
        assert_eq!(mv.get("revision").and_then(|v| v.as_u64()), Some(2));

        // Verify NAV order is now [T3, T1, T2]
        let (st, nav) = json_req(
            srv.addr,
            "GET",
            &format!("/api/v1/kb/playlist/nav/{mix_oid}"),
            None,
            &[],
        );
        assert_eq!(st, 200);
        let nav_order: Vec<&str> = nav.get("aspects").unwrap().as_array().unwrap()[0]
            .get("facts")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|f| {
                f.get("args").unwrap().as_array().unwrap()[1]
                    .get("display")
                    .unwrap()
                    .as_str()
                    .unwrap()
            })
            .collect();
        assert_eq!(nav_order, vec!["T3", "T1", "T2"]);

        // Verify GET /revisions & GET /diff?from=1&to=2
        let (st, revs) = json_req(srv.addr, "GET", "/api/v1/kb/playlist/revisions", None, &[]);
        assert_eq!(st, 200);
        assert_eq!(revs.get("revisions").unwrap().as_array().unwrap().len(), 2);

        let (st, diff) = json_req(
            srv.addr,
            "GET",
            "/api/v1/kb/playlist/diff?from=1&to=2",
            None,
            &[],
        );
        assert_eq!(st, 200);
        assert!(diff.get("added").unwrap().as_u64().unwrap() >= 1);
        assert!(diff.get("removed").unwrap().as_u64().unwrap() >= 1);

        // Restore rev #1 -> order becomes [T1, T2, T3] at rev 3, then Undo -> back to [T3, T1, T2] at rev 4
        let (st, restored) = json_req(
            srv.addr,
            "POST",
            "/api/v1/kb/playlist/revisions/1/restore",
            Some("{}"),
            &[("If-Match", "\"2\"")],
        );
        assert_eq!(st, 200);
        assert_eq!(
            restored
                .get("workspace")
                .and_then(|w| w.get("revision"))
                .and_then(|v| v.as_u64()),
            Some(3)
        );

        let (st, _) = json_req(
            srv.addr,
            "POST",
            "/api/v1/kb/playlist/undo",
            Some("{}"),
            &[],
        );
        assert_eq!(st, 200);

        // Verify Ego-Graph endpoint + VR provenance fact_id on family
        let (st, ego) = json_req(
            srv.addr,
            "GET",
            &format!("/api/v1/kb/playlist/graph?mode=data&focus={mix_oid}&hops=1"),
            None,
            &[],
        );
        assert_eq!(st, 200);
        assert_eq!(
            ego.get("focus_object_id").and_then(|v| v.as_u64()),
            Some(mix_oid)
        );
        assert_eq!(ego.get("hops").and_then(|v| v.as_u64()), Some(1));

        let (st, qf) = json_req(
            srv.addr,
            "POST",
            "/api/v1/kb/family/query",
            Some(r#"{"expr":"Брат(Анна, B)","trace":true}"#),
            &[],
        );
        assert_eq!(st, 200);
        let first_child = &qf.get("rows").unwrap().as_array().unwrap()[0]
            .get("trace")
            .unwrap()
            .get("children")
            .unwrap()
            .as_array()
            .unwrap()[0];
        assert!(first_child
            .get("fact_id")
            .and_then(|v| v.as_u64())
            .is_some());
        assert!(!first_child
            .get("object_ids")
            .unwrap()
            .as_array()
            .unwrap()
            .is_empty());

        srv.stop();
    }

    // Phase 2: Restart server from same data_dir and verify LIST order + saved revisions survive!
    {
        let srv = spawn_server(ServerConfig {
            host: "127.0.0.1".to_string(),
            port: 0,
            load_demos: true,
            roget_path: None,
            data_dir: Some(data_dir.clone()),
            ..Default::default()
        })
        .expect("spawn server phase 2");

        let (st, revs) = json_req(srv.addr, "GET", "/api/v1/kb/playlist/revisions", None, &[]);
        assert_eq!(st, 200);
        assert_eq!(revs.get("revisions").unwrap().as_array().unwrap().len(), 4);

        let (st, diff) = json_req(
            srv.addr,
            "GET",
            "/api/v1/kb/playlist/diff?from=1&to=4",
            None,
            &[],
        );
        assert_eq!(st, 200);
        assert!(diff.get("added").unwrap().as_u64().unwrap() >= 1);

        // Find Mix OID in restarted workspace and verify order is [T3, T1, T2]
        let (st, facts_resp) = json_req(srv.addr, "GET", "/api/v1/kb/playlist/facts", None, &[]);
        assert_eq!(st, 200);
        let facts = facts_resp.get("facts").and_then(|v| v.as_array()).unwrap();
        let new_mix_oid = facts
            .iter()
            .find(|f| f.get("relation").and_then(|v| v.as_str()) == Some("Contains"))
            .unwrap()
            .get("args")
            .unwrap()
            .as_array()
            .unwrap()[0]
            .get("object_id")
            .unwrap()
            .as_u64()
            .unwrap();
        let (st, nav) = json_req(
            srv.addr,
            "GET",
            &format!("/api/v1/kb/playlist/nav/{new_mix_oid}"),
            None,
            &[],
        );
        assert_eq!(st, 200);
        let nav_order: Vec<&str> = nav.get("aspects").unwrap().as_array().unwrap()[0]
            .get("facts")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|f| {
                f.get("args").unwrap().as_array().unwrap()[1]
                    .get("display")
                    .unwrap()
                    .as_str()
                    .unwrap()
            })
            .collect();
        assert_eq!(nav_order, vec!["T3", "T1", "T2"]);

        srv.stop();
    }

    let _ = fs::remove_dir_all(&data_dir);
}
