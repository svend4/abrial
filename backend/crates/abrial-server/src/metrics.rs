//! Lock-free Prometheus metrics collector (`GET /metrics`, text/plain; version=0.0.4).

use crate::state::WorkspaceManager;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

#[derive(Default)]
pub struct ServerMetrics {
    pub requests_2xx: AtomicU64,
    pub requests_4xx: AtomicU64,
    pub requests_5xx: AtomicU64,
    pub requests_other: AtomicU64,

    pub duration_ms_sum: AtomicU64,
    pub duration_count: AtomicU64,
    pub bucket_le_5ms: AtomicU64,
    pub bucket_le_25ms: AtomicU64,
    pub bucket_le_100ms: AtomicU64,
    pub bucket_le_500ms: AtomicU64,
    pub bucket_inf: AtomicU64,

    pub rate_limited_total: AtomicU64,
    pub auth_rejected_total: AtomicU64,
    pub queue_rejected_total: AtomicU64,
    pub rule_tx_committed_total: AtomicU64,
    pub rule_tx_rolled_back_total: AtomicU64,
}

impl ServerMetrics {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record_request(&self, status: u16, duration_ms: u64) {
        match status {
            200..=299 => self.requests_2xx.fetch_add(1, Ordering::Relaxed),
            400..=499 => self.requests_4xx.fetch_add(1, Ordering::Relaxed),
            500..=599 => self.requests_5xx.fetch_add(1, Ordering::Relaxed),
            _ => self.requests_other.fetch_add(1, Ordering::Relaxed),
        };
        self.duration_ms_sum
            .fetch_add(duration_ms, Ordering::Relaxed);
        self.duration_count.fetch_add(1, Ordering::Relaxed);
        if duration_ms <= 5 {
            self.bucket_le_5ms.fetch_add(1, Ordering::Relaxed);
        }
        if duration_ms <= 25 {
            self.bucket_le_25ms.fetch_add(1, Ordering::Relaxed);
        }
        if duration_ms <= 100 {
            self.bucket_le_100ms.fetch_add(1, Ordering::Relaxed);
        }
        if duration_ms <= 500 {
            self.bucket_le_500ms.fetch_add(1, Ordering::Relaxed);
        }
        self.bucket_inf.fetch_add(1, Ordering::Relaxed);
    }

    pub fn inc_rate_limited(&self) {
        self.rate_limited_total.fetch_add(1, Ordering::Relaxed);
    }

    pub fn inc_auth_rejected(&self) {
        self.auth_rejected_total.fetch_add(1, Ordering::Relaxed);
    }

    pub fn inc_queue_rejected(&self) {
        self.queue_rejected_total.fetch_add(1, Ordering::Relaxed);
    }

    pub fn inc_rule_tx_committed(&self) {
        self.rule_tx_committed_total.fetch_add(1, Ordering::Relaxed);
    }

    pub fn inc_rule_tx_rolled_back(&self) {
        self.rule_tx_rolled_back_total
            .fetch_add(1, Ordering::Relaxed);
    }

    /// Renders metrics in Prometheus 0.0.4 text exposition format.
    pub fn render_prometheus(&self, state: &Arc<RwLock<WorkspaceManager>>) -> String {
        let (ws_count, obj_total, fact_total, rule_total, prim_total) = match state.read() {
            Ok(mgr) => {
                let mut objs = 0usize;
                let mut facts = 0usize;
                let mut rules = 0usize;
                let mut prims = 0usize;
                for ws in mgr.workspaces.values() {
                    let st = ws.network.stats();
                    objs += st.user_objects;
                    facts += st.user_facts;
                    rules += st.rules;
                    prims += ws.network.custom_primitives().count();
                }
                (mgr.workspaces.len(), objs, facts, rules, prims)
            }
            Err(_) => (0, 0, 0, 0, 0),
        };

        let r2 = self.requests_2xx.load(Ordering::Relaxed);
        let r4 = self.requests_4xx.load(Ordering::Relaxed);
        let r5 = self.requests_5xx.load(Ordering::Relaxed);
        let ro = self.requests_other.load(Ordering::Relaxed);
        let dsum = self.duration_ms_sum.load(Ordering::Relaxed);
        let dcnt = self.duration_count.load(Ordering::Relaxed);
        let b5 = self.bucket_le_5ms.load(Ordering::Relaxed);
        let b25 = self.bucket_le_25ms.load(Ordering::Relaxed);
        let b100 = self.bucket_le_100ms.load(Ordering::Relaxed);
        let b500 = self.bucket_le_500ms.load(Ordering::Relaxed);
        let binf = self.bucket_inf.load(Ordering::Relaxed);
        let rl = self.rate_limited_total.load(Ordering::Relaxed);
        let ar = self.auth_rejected_total.load(Ordering::Relaxed);
        let qr = self.queue_rejected_total.load(Ordering::Relaxed);
        let tc = self.rule_tx_committed_total.load(Ordering::Relaxed);
        let tr = self.rule_tx_rolled_back_total.load(Ordering::Relaxed);

        format!(
            "# HELP abrial_http_requests_total Total HTTP requests handled by status class.\n\
             # TYPE abrial_http_requests_total counter\n\
             abrial_http_requests_total{{status_class=\"2xx\"}} {r2}\n\
             abrial_http_requests_total{{status_class=\"4xx\"}} {r4}\n\
             abrial_http_requests_total{{status_class=\"5xx\"}} {r5}\n\
             abrial_http_requests_total{{status_class=\"other\"}} {ro}\n\
             # HELP abrial_http_request_duration_ms HTTP request latency histogram in milliseconds.\n\
             # TYPE abrial_http_request_duration_ms histogram\n\
             abrial_http_request_duration_ms_bucket{{le=\"5\"}} {b5}\n\
             abrial_http_request_duration_ms_bucket{{le=\"25\"}} {b25}\n\
             abrial_http_request_duration_ms_bucket{{le=\"100\"}} {b100}\n\
             abrial_http_request_duration_ms_bucket{{le=\"500\"}} {b500}\n\
             abrial_http_request_duration_ms_bucket{{le=\"+Inf\"}} {binf}\n\
             abrial_http_request_duration_ms_sum {dsum}\n\
             abrial_http_request_duration_ms_count {dcnt}\n\
             # HELP abrial_http_rate_limited_total Total requests rejected with 429 Too Many Requests.\n\
             # TYPE abrial_http_rate_limited_total counter\n\
             abrial_http_rate_limited_total {rl}\n\
             # HELP abrial_http_auth_rejected_total Total requests rejected with 401/403 Auth/RBAC.\n\
             # TYPE abrial_http_auth_rejected_total counter\n\
             abrial_http_auth_rejected_total {ar}\n\
             # HELP abrial_http_queue_rejected_total Total connections rejected by full worker queue (503).\n\
             # TYPE abrial_http_queue_rejected_total counter\n\
             abrial_http_queue_rejected_total {qr}\n\
             # HELP abrial_rule_tx_committed_total Total production rule transactions committed.\n\
             # TYPE abrial_rule_tx_committed_total counter\n\
             abrial_rule_tx_committed_total {tc}\n\
             # HELP abrial_rule_tx_rolled_back_total Total production rule transactions rolled back.\n\
             # TYPE abrial_rule_tx_rolled_back_total counter\n\
             abrial_rule_tx_rolled_back_total {tr}\n\
             # HELP abrial_workspaces_count Active knowledge base workspaces loaded in memory.\n\
             # TYPE abrial_workspaces_count gauge\n\
             abrial_workspaces_count {ws_count}\n\
             # HELP abrial_objects_total Total user objects across all workspaces.\n\
             # TYPE abrial_objects_total gauge\n\
             abrial_objects_total {obj_total}\n\
             # HELP abrial_facts_total Total user facts across all workspaces.\n\
             # TYPE abrial_facts_total gauge\n\
             abrial_facts_total {fact_total}\n\
             # HELP abrial_rules_total Total production rules across all workspaces.\n\
             # TYPE abrial_rules_total gauge\n\
             abrial_rules_total {rule_total}\n\
             # HELP abrial_custom_primitives_total Total DB-stored CUSTOM_PRIMITIVE plugins.\n\
             # TYPE abrial_custom_primitives_total gauge\n\
             abrial_custom_primitives_total {prim_total}\n"
        )
    }
}
