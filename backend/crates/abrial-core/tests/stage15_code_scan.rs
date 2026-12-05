use abrial_core::{
    builtin_cartridge_catalog, code_grep_scope, code_grep_scope_report_to_json,
    code_structural_match, handle_mcp_jsonrpc, parse_json, structural_scan_report_to_json,
    CodeFileInput, CodeLanguage, CodeScanIngestRequest, IngestMode, Network, QueryOptions,
    StructuralMatchOptions,
};

const KOTLIN_ORDERS: &str = r#"package com.ecom.orders

import org.springframework.web.bind.annotation.*

/**
 * Legacy docs: do NOT match @GetMapping("/fake-javadoc")
 * Also ignore kafkaTemplate.send("fake.topic", payload)
 */
@RestController
class OrdersController(private val kafkaTemplate: KafkaTemplate<String, String>) {
    val helpNote = "use @PostMapping(\"/fake-string\") for testing"

    @PostMapping("/api/v1/orders")
    fun createOrder(req: OrderReq): String {
        kafkaTemplate.send("orders.created", req.id)
        return "ok"
    }
}
"#;

const GO_BILLING: &str = r#"package billing

import "github.com/gin-gonic/gin"

func RegisterRoutes(router *gin.Engine, cfg Config) {
    // router.GET("/commented-out", FakeHandler)
    router.GET("/api/v1/invoices", HandleListInvoices)
    for _, route := range cfg.Routes {
        router.Handle(route.Method, route.Path, route.Handler)
    }
}

func StartConsumer(consumer Consumer) {
    consumer.Subscribe("orders.created")
}
"#;

const PHP_ROUTES: &str = r#"<?php
# Comment with Route::get('/fake', 'Fake')
Route::post('/api/v1/checkout', [CheckoutController::class, 'submit']);

#[Route('/api/v1/status')]
function statusAction() {
    KafkaProducer::send('checkout.done', $payload);
}
"#;

const RUBY_AND_ELIXIR_RUBY: &str = r#"Rails.application.routes.draw do
  # get "/commented", to: "fake#index"
  resources :orders
  get "/health", to: "health#show"
end
"#;

const ELIXIR_CONSUMER: &str = r#"defmodule MyApp.OrdersConsumer do
  use MyApp.KafkaConsumer, topic: "orders.created"
  get "/api/v1/ping", PingController, :index
end
"#;

#[test]
fn stage15_two_stage_grep_scope_and_structural_capture_rejects_comments_and_warns_macros() {
    let files = vec![
        CodeFileInput {
            path: "OrdersController.kt".to_string(),
            content: KOTLIN_ORDERS.to_string(),
            language: CodeLanguage::Auto,
        },
        CodeFileInput {
            path: "billing_worker.go".to_string(),
            content: GO_BILLING.to_string(),
            language: CodeLanguage::Auto,
        },
        CodeFileInput {
            path: "routes/api.php".to_string(),
            content: PHP_ROUTES.to_string(),
            language: CodeLanguage::Auto,
        },
        CodeFileInput {
            path: "config/routes.rb".to_string(),
            content: RUBY_AND_ELIXIR_RUBY.to_string(),
            language: CodeLanguage::Auto,
        },
        CodeFileInput {
            path: "lib/orders_consumer.ex".to_string(),
            content: ELIXIR_CONSUMER.to_string(),
            language: CodeLanguage::Auto,
        },
    ];

    // Stage 1: Wide Scope-Grep (faithful grep-ast with `│`, `█`, `⋮` + comment FP counter)
    let s1 = code_grep_scope(
        &files,
        "@GetMapping|@PostMapping|router\\.GET",
        false,
        false,
    )
    .expect("stage 1 grep");
    assert_eq!(s1.files_matched, 2);
    assert!(
        s1.false_positive_comment_hits >= 3,
        "expected Javadoc, string literal, and Go // comment hits: {s1:?}"
    );
    let kt_match = s1
        .matches
        .iter()
        .find(|m| m.path == "OrdersController.kt")
        .unwrap();
    assert!(kt_match.rendered_context.contains('█'));
    assert!(kt_match.rendered_context.contains('│'));
    assert!(kt_match.rendered_context.contains("class OrdersController"));
    assert!(parse_json(&code_grep_scope_report_to_json(&s1)).is_ok());

    // Stage 2: Comment/string-immune Structural Capture across all 5 languages!
    let s2 = code_structural_match(&files, &StructuralMatchOptions::default()).expect("stage 2");
    assert!(parse_json(&structural_scan_report_to_json(&s2)).is_ok());
    assert!(
        s2.rejected_false_positives >= 3,
        "Stage 2 must reject Javadoc/string/comment FPs: {s2:?}"
    );
    assert!(s2.false_positive_reduction_pct > 0);
    assert!(!s2.rag_fallback_recommended);

    // Must NOT include any fake Javadoc / string / comment paths!
    for m in &s2.matches {
        assert!(
            !m.raw_line.contains("fake-javadoc")
                && !m.raw_line.contains("fake-string")
                && !m.raw_line.contains("commented-out")
                && !m.raw_line.contains("fake.topic"),
            "False positive leaked into Stage 2: {m:?}"
        );
    }

    // Verify Kotlin Spring POST + KafkaTemplate captures
    assert!(s2.matches.iter().any(|m| {
        m.rule_id == "kotlin-spring-endpoint"
            && m.captures.get("METHOD").map(String::as_str) == Some("POST")
            && m.captures.get("PATH").map(String::as_str) == Some("/api/v1/orders")
            && m.captures.get("HANDLER").map(String::as_str) == Some("createOrder")
    }));
    assert!(s2.matches.iter().any(|m| {
        m.rule_id == "kotlin-kafka-send"
            && m.captures.get("TOPIC").map(String::as_str) == Some("orders.created")
    }));

    // Verify PHP 8 #[Route] attribute is NOT stripped as a `#` comment!
    assert!(s2.matches.iter().any(|m| {
        m.rule_id == "php-symfony-route"
            && m.captures.get("PATH").map(String::as_str) == Some("/api/v1/status")
    }));

    // Verify Go dynamic loop, Ruby `resources :orders`, and Elixir macro warnings!
    let all_warns = s2.macro_or_dynamic_warnings.join("\n");
    assert!(
        all_warns.contains("DYNAMIC_ROUTE_LOOP"),
        "warns: {all_warns}"
    );
    assert!(
        all_warns.contains("METAPROGRAMMING_EXPANSION"),
        "warns: {all_warns}"
    );
    assert!(
        all_warns.contains("MACRO_METAPROGRAMMING_WARNING"),
        "warns: {all_warns}"
    );

    // Custom `$VAR` structural DSL capture (`$ROUTER.GET($PATH, $HANDLER)`)
    let custom = code_structural_match(
        &files,
        &StructuralMatchOptions {
            custom_pattern: Some("$ROUTER.GET($PATH, $HANDLER)".to_string()),
            inside_scope: Some("function".to_string()),
            service_name: None,
        },
    )
    .expect("custom dsl");
    assert_eq!(custom.stage2_confirmed_matches, 1);
    assert_eq!(
        custom.matches[0].captures.get("PATH").map(String::as_str),
        Some("/api/v1/invoices")
    );
    assert_eq!(
        custom.matches[0]
            .captures
            .get("HANDLER")
            .map(String::as_str),
        Some("HandleListInvoices")
    );

    // Empty/unrelated code triggers RAG fallback recommendation
    let empty_scan = code_structural_match(
        &[CodeFileInput {
            path: "math.go".to_string(),
            content: "package math\nfunc Add(a, b int) int { return a + b }\n".to_string(),
            language: CodeLanguage::Go,
        }],
        &StructuralMatchOptions::default(),
    )
    .unwrap();
    assert!(empty_scan.rag_fallback_recommended);
}

#[test]
fn stage15_code_ingest_virt_event_flow_drift_mcp_and_4th_cartridge() {
    let mut net = Network::new();

    // 1. Ingest Kotlin producer + Go consumer directly (status="extracted_code") -> derive transitive CodeEventFlow!
    let files_v1 = vec![
        CodeFileInput {
            path: "OrdersController.kt".to_string(),
            content: KOTLIN_ORDERS.to_string(),
            language: CodeLanguage::Kotlin,
        },
        CodeFileInput {
            path: "billing_worker.go".to_string(),
            content: GO_BILLING.to_string(),
            language: CodeLanguage::Go,
        },
    ];
    let ing1 = net
        .ingest_code_scan(&CodeScanIngestRequest {
            files: files_v1,
            version: "v1".to_string(),
            mode: IngestMode::AssertDirect,
            actor_id: "code_scanner".to_string(),
            check_anchor_impact: true,
            timestamp: 1000,
            ..CodeScanIngestRequest::default()
        })
        .expect("ingest code v1");
    assert!(ing1.asserted_facts_count >= 6);
    assert!(ing1.changed_anchors.is_empty());

    // Query derived VIRT CodeEventFlow(P, T, C): OrdersController -> Topic_orders_created -> billing_worker!
    let qr = net
        .query_str(
            "CodeEventFlow(P, T, C)",
            QueryOptions {
                allow_open_scan: true,
                ..QueryOptions::default()
            },
        )
        .expect("query CodeEventFlow");
    assert!(
        !qr.rows.is_empty(),
        "expected transitive CodeEventFlow derived across Kotlin producer & Go consumer"
    );

    // 2. Modify OrdersController.kt on line 15 and re-ingest in DraftL2 mode -> detects anchor drift + plants L2 Machine drafts!
    let kt_v2 = KOTLIN_ORDERS.replace("req.id", "req.orderUuid");
    let ing2 = net
        .ingest_code_scan(&CodeScanIngestRequest {
            files: vec![CodeFileInput {
                path: "OrdersController.kt".to_string(),
                content: kt_v2,
                language: CodeLanguage::Kotlin,
            }],
            version: "v2".to_string(),
            mode: IngestMode::DraftL2,
            actor_id: "code_scanner".to_string(),
            check_anchor_impact: true,
            timestamp: 1010,
            ..CodeScanIngestRequest::default()
        })
        .expect("ingest code v2");
    assert!(
        !ing2.changed_anchors.is_empty(),
        "expected CodeSourceAnchor drift when handler line changed"
    );
    assert!(ing2.planted_l2_cell_ids.len() >= 2);

    // 3. MCP tool calls: abrial_code_grep_scope + abrial_code_structural_match (with plant_l2=true)
    let mcp_s1_req = parse_json(&format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"abrial_code_grep_scope","arguments":{{"pattern":"@PostMapping|@GetMapping","files":[{{"path":"OrdersController.kt","content":{}}}]}}}}}}"#,
        abrial_core::json::json_str(KOTLIN_ORDERS)
    ))
    .unwrap();
    let mcp_s1 = handle_mcp_jsonrpc(&mut net, &mcp_s1_req, 1020);
    assert!(!mcp_s1.mutated);
    assert!(mcp_s1.response_json.unwrap().contains("OrdersController"));

    let mcp_s2_req = parse_json(&format!(
        r#"{{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{{"name":"abrial_code_structural_match","arguments":{{"plant_l2":true,"files":[{{"path":"OrdersController.kt","content":{}}}]}}}}}}"#,
        abrial_core::json::json_str(KOTLIN_ORDERS)
    ))
    .unwrap();
    let mcp_s2 = handle_mcp_jsonrpc(&mut net, &mcp_s2_req, 1021);
    assert!(mcp_s2.mutated);
    let mcp_s2_body = mcp_s2.response_json.unwrap();
    assert!(mcp_s2_body.contains("Human Guardian ACCEPT required"));

    // 4. 4th built-in Ed25519 cartridge `microservice-api-kafka-audit` verifies & passes embedded :TEST
    let catalog = builtin_cartridge_catalog();
    let ms_pack = catalog
        .iter()
        .find(|p| p.cartridge_id == "microservice-api-kafka-audit")
        .expect("4th cartridge present");
    let mut fresh = Network::new();
    let inst = fresh
        .install_cartridge_pack(ms_pack, true)
        .expect("install 4th cartridge");
    assert!(inst.ed25519_verified);
    assert!(inst.tests.passed >= 1 && inst.tests.failed == 0);
}
