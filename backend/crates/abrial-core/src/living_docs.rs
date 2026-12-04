//! Stage 13: Living Documentation & Multimodal Narrative Specification Generator
//! (`Wave 3 #14: Code = Docs` + `Wave 4 #22: Graph <-> Matrix <-> Narrative Text`).
//!
//! Synthesizes a self-contained, zero-CDN HTML5 portal and GitHub-flavored Markdown report
//! directly from the live Abrial `Network`:
//! 1. Telemetry, Static Analysis (stratification/conflicts), and `:TEST(...)` pass/fail summary.
//! 2. Ontology & Schema Catalog (all user `CLASS` + `ISA` + `CATEG` + n-ary `LINK`s).
//! 3. Active Logic (`RULE` & `VIRT`) with RU/EN narrative explanations, canonical DDL, and Mermaid flowcharts.
//! 4. Graph-Matrix Coverage & Evidence Anchors (`Matrix <-> Graph`, honest zero denominators, `Mentioned != Applicable`).
//! 5. Cryptographic Trust & Compliance Appendix (`Ed25519` actors, `TrustLedger` integrity, `doc_sha256`, optional Ed25519 signature).

use crate::ed25519::Ed25519Keypair;
use crate::error::{AbrialError, AbrialResult};
use crate::ids::LinkType;
use crate::matrix_graph::MatrixGraphFilter;
use crate::sha256::sha256_hex;
use crate::storage::Network;

/// Configuration options for generating a Living Documentation portal.
#[derive(Debug, Clone)]
pub struct LivingDocOptions {
    pub title: Option<String>,
    /// Output language: `"ru"` (default) or `"en"`.
    pub locale: String,
    pub include_matrix_graph: bool,
    pub include_trust_appendix: bool,
    pub include_mermaid: bool,
    pub matrix_row_class: Option<String>,
    pub matrix_col_class: Option<String>,
    pub generated_at: u64,
    /// Optional 64-char hex Ed25519 seed to cryptographically sign `doc_sha256`.
    pub signing_seed_hex: Option<String>,
    pub signer_id: Option<String>,
}

impl Default for LivingDocOptions {
    fn default() -> Self {
        Self {
            title: None,
            locale: "ru".to_string(),
            include_matrix_graph: true,
            include_trust_appendix: true,
            include_mermaid: true,
            matrix_row_class: None,
            matrix_col_class: None,
            generated_at: 0,
            signing_seed_hex: None,
            signer_id: None,
        }
    }
}

/// Complete self-contained Living Documentation output in Markdown + HTML + cryptographic digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LivingDocReport {
    pub title: String,
    pub locale: String,
    pub generated_at: u64,
    pub classes_count: usize,
    pub links_count: usize,
    pub facts_count: usize,
    pub rules_count: usize,
    pub associations_count: usize,
    pub tests_passed: usize,
    pub tests_total: usize,
    pub stratified: bool,
    pub trust_valid: bool,
    pub trust_signatures: usize,
    pub doc_sha256: String,
    pub signer_id: Option<String>,
    pub signer_pubkey_hex: Option<String>,
    pub signature_hex: Option<String>,
    pub markdown: String,
    pub html: String,
}

/// Escapes HTML special characters to guarantee XSS-safe rendering of user knowledge bases.
pub fn html_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

impl Network {
    /// Generates a complete Living Documentation specification (`Markdown` + self-contained `HTML5`)
    /// directly from the live Nucleo schema, rules, VR associations, Matrix-Graph coverage, and TrustLedger.
    pub fn generate_living_documentation(
        &self,
        opts: &LivingDocOptions,
    ) -> AbrialResult<LivingDocReport> {
        let is_ru = !opts.locale.trim().eq_ignore_ascii_case("en");
        let locale = if is_ru {
            "ru".to_string()
        } else {
            "en".to_string()
        };
        let title = opts
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| {
                if is_ru {
                    "Живая спецификация базы знаний Abrial".to_string()
                } else {
                    "Abrial Living Knowledge Base Specification".to_string()
                }
            });

        let stats = self.stats();
        let analysis = self.analyze_rules();
        let tests_report = self.run_tests();
        let trust_check = self.verify_trust_ledger();
        let dataflows = self.list_dataflow_graphs();

        let mut user_classes: Vec<_> = self.classes().filter(|c| !c.is_nucleo).collect();
        user_classes.sort_by(|a, b| a.name.cmp(&b.name));

        let mut user_links: Vec<_> = self
            .links()
            .filter(|l| !l.is_nucleo && l.ltype != LinkType::Event)
            .collect();
        user_links.sort_by(|a, b| a.name.cmp(&b.name));

        // Optional Matrix <-> Graph projection over primary class.
        let matrix_proj = if opts.include_matrix_graph && !user_classes.is_empty() {
            let rc = opts
                .matrix_row_class
                .clone()
                .unwrap_or_else(|| user_classes[0].name.clone());
            let cc = opts.matrix_col_class.clone().unwrap_or_else(|| rc.clone());
            self.project_matrix_graph(&MatrixGraphFilter {
                row_class: rc,
                col_class: cc,
                include_derived: true,
                ..MatrixGraphFilter::default()
            })
            .ok()
        } else {
            None
        };
        let matrix_verify = matrix_proj.as_ref().map(|p| self.verify_matrix_graph(p));

        // ---------------------------------------------------------------------
        // 1. Build GitHub-Flavored Markdown
        // ---------------------------------------------------------------------
        let mut md = String::new();
        md.push_str(&format!("# {title}\n\n"));
        if is_ru {
            md.push_str("> Автоматически сгенерированная живая спецификация (Код = Документация) из активной семантической сети **Abrial v3.5**.\n\n");
            md.push_str("## 1. Паспорт и телеметрия\n\n");
            md.push_str("| Метрика | Значение |\n| --- | --- |\n");
            md.push_str(&format!("| Классы (`CLASS`) | {} |\n", stats.user_classes));
            md.push_str(&format!("| Связи (`LINK`) | {} |\n", stats.user_links));
            md.push_str(&format!("| Объекты | {} |\n", stats.user_objects));
            md.push_str(&format!("| Факты | {} |\n", stats.user_facts));
            md.push_str(&format!(
                "| Виртуальные ассоциации (`VIRT`) | {} |\n",
                stats.associations
            ));
            md.push_str(&format!(
                "| Продукционные правила (`RULE`) | {} |\n",
                stats.rules
            ));
            md.push_str(&format!(
                "| Стратификация правил | {} (конфликтов: {}, циклов: {}) |\n",
                if analysis.stratified {
                    "✓ Да"
                } else {
                    "⚠ Нет"
                },
                analysis.conflicts.len(),
                analysis.rule_cycles.len()
            ));
            md.push_str(&format!(
                "| Встроенные тесты (`:TEST`) | {} / {} пройдено |\n",
                tests_report.passed, tests_report.total
            ));
            md.push_str(&format!(
                "| Крипто-целостность (`SHA-256 + Ed25519`) | {} ({} подписей) |\n\n",
                if trust_check.valid {
                    "✓ VALID"
                } else {
                    "✗ TAMPERED"
                },
                trust_check.valid_signatures
            ));
        } else {
            md.push_str("> Auto-generated Living Specification (Code = Docs) synthesized directly from the live **Abrial v3.5** semantic network.\n\n");
            md.push_str("## 1. Executive Telemetry\n\n");
            md.push_str("| Metric | Value |\n| --- | --- |\n");
            md.push_str(&format!("| Classes (`CLASS`) | {} |\n", stats.user_classes));
            md.push_str(&format!("| Links (`LINK`) | {} |\n", stats.user_links));
            md.push_str(&format!("| Objects | {} |\n", stats.user_objects));
            md.push_str(&format!("| Ground Facts | {} |\n", stats.user_facts));
            md.push_str(&format!(
                "| Virtual Associations (`VIRT`) | {} |\n",
                stats.associations
            ));
            md.push_str(&format!(
                "| Production Rules (`RULE`) | {} |\n",
                stats.rules
            ));
            md.push_str(&format!(
                "| Rule Stratification | {} (conflicts: {}, cycles: {}) |\n",
                if analysis.stratified {
                    "✓ Stratified"
                } else {
                    "⚠ Unstratified"
                },
                analysis.conflicts.len(),
                analysis.rule_cycles.len()
            ));
            md.push_str(&format!(
                "| Embedded `:TEST(...)` Cases | {} / {} passed |\n",
                tests_report.passed, tests_report.total
            ));
            md.push_str(&format!(
                "| Cryptographic Trust (`SHA-256 + Ed25519`) | {} ({} signatures) |\n\n",
                if trust_check.valid {
                    "✓ VALID"
                } else {
                    "✗ TAMPERED"
                },
                trust_check.valid_signatures
            ));
        }

        // Section 2: Ontology & Schema
        md.push_str(if is_ru {
            "## 2. Каталог онтологии и схемы (Nucleo)\n\n### Классы (`CLASS`)\n\n"
        } else {
            "## 2. Ontology & Schema Catalog (Nucleo)\n\n### Classes (`CLASS`)\n\n"
        });
        if user_classes.is_empty() {
            md.push_str(if is_ru {
                "_Пользовательские классы не определены._\n\n"
            } else {
                "_No user classes defined._\n\n"
            });
        } else {
            md.push_str("| Class | CATEG | ISA | GENLK |\n| --- | --- | --- | --- |\n");
            for c in &user_classes {
                let isa: Vec<String> = c
                    .parents
                    .iter()
                    .filter_map(|pid| self.class_def(*pid).map(|p| p.name.clone()))
                    .collect();
                md.push_str(&format!(
                    "| `{}` | `{}` | {} | {} |\n",
                    c.name,
                    c.categ.as_str(),
                    if isa.is_empty() {
                        "—".to_string()
                    } else {
                        isa.join(", ")
                    },
                    c.genlk_name.as_deref().unwrap_or("—")
                ));
            }
            md.push('\n');
        }

        md.push_str(if is_ru {
            "### Связи (`LINK`)\n\n"
        } else {
            "### Relations (`LINK`)\n\n"
        });
        if user_links.is_empty() {
            md.push_str(if is_ru {
                "_Пользовательские связи не определены._\n\n"
            } else {
                "_No user relations defined._\n\n"
            });
        } else {
            md.push_str("| Link | Type | Arity | Aspects |\n| --- | --- | :-: | --- |\n");
            for l in &user_links {
                let asps: Vec<String> = l
                    .aspects
                    .iter()
                    .map(|a| format!("`{}:{}`", a.name, a.form.format_ddl()))
                    .collect();
                md.push_str(&format!(
                    "| `{}` | `{}` | {} | {} |\n",
                    l.name,
                    l.ltype.as_str(),
                    l.arity(),
                    asps.join(", ")
                ));
            }
            md.push('\n');
        }

        // Section 3: Rules & VR with Narrative + Mermaid
        md.push_str(if is_ru {
            "## 3. Активные правила (`RULE`) и виртуальные связи (`VIRT`)\n\n"
        } else {
            "## 3. Active Production Rules (`RULE`) & Virtual Associations (`VIRT`)\n\n"
        });
        if dataflows.is_empty() {
            md.push_str(if is_ru {
                "_Правила и виртуальные ассоциации пока не заданы._\n\n"
            } else {
                "_No rules or virtual associations defined yet._\n\n"
            });
        } else {
            for df in &dataflows {
                md.push_str(&format!(
                    "### `{}` (`{}`)\n\n",
                    df.name,
                    df.kind.as_str().to_uppercase()
                ));
                md.push_str(if is_ru {
                    &df.narrative_ru
                } else {
                    &df.narrative_en
                });
                md.push_str("\n\n```abrial\n");
                md.push_str(&df.canonical_ddl);
                md.push_str("\n```\n\n");
                if opts.include_mermaid {
                    md.push_str("```mermaid\n");
                    md.push_str(&df.mermaid_flowchart);
                    md.push_str("```\n\n");
                }
            }
        }

        // Section 4: Matrix <-> Graph Coverage & Anchors
        if let Some(ref proj) = matrix_proj {
            md.push_str(if is_ru {
                "## 4. Покрытие `Matrix ↔ Graph` и первоисточники\n\n"
            } else {
                "## 4. `Matrix ↔ Graph` Coverage & Evidence Anchors\n\n"
            });
            md.push_str(&format!(
                "- **Slice:** `{} × {}` · Direct: `{}` · Derived: `{}` · Coverage: **`{}`**\n",
                proj.row_class,
                proj.col_class,
                proj.denominator.direct_count,
                proj.denominator.derived_count,
                proj.denominator.coverage_summary
            ));
            if let Some(ref mv) = matrix_verify {
                md.push_str(&format!(
                    "- **Verify Gate:** `{}` (`reversible={}`, `unique_anchors={}`, `indep_review={}`)\n\n",
                    if mv.all_ok { "ALL PASSED" } else { "ISSUES" },
                    mv.reversible_ok,
                    mv.unique_anchors_ok,
                    mv.independent_review_ok
                ));
            }
            if !proj.edges.is_empty() {
                md.push_str("| From | To | Relation | Kind | Status | Anchors |\n| --- | --- | --- | --- | --- | --- |\n");
                for e in proj.edges.iter().take(40) {
                    let anc: Vec<String> = e
                        .sources
                        .iter()
                        .map(|s| format!("`{}::{}`", s.file, s.anchor))
                        .collect();
                    md.push_str(&format!(
                        "| `{}` | `{}` | `{}` | `{}` | `{}` | {} |\n",
                        e.from_label,
                        e.to_label,
                        e.relation,
                        e.kind.as_str(),
                        e.status.as_str(),
                        if anc.is_empty() {
                            "—".to_string()
                        } else {
                            anc.join("; ")
                        }
                    ));
                }
                md.push('\n');
            }
        }

        // Section 5: Trust & Compliance Appendix
        if opts.include_trust_appendix {
            md.push_str(if is_ru {
                "## 5. Крипто-реестр доверия (`Ed25519`) и комплаенс\n\n"
            } else {
                "## 5. Cryptographic Trust Registry (`Ed25519`) & Compliance Appendix\n\n"
            });
            md.push_str(&format!(
                "- **TrustLedger:** `{}` · Valid Ed25519 signatures: `{}` · Head: `{}`\n",
                if trust_check.valid {
                    "VALID"
                } else {
                    "TAMPERED"
                },
                trust_check.valid_signatures,
                trust_check.head_hash
            ));
            md.push_str(&format!(
                "- **Dialog 2D (`L1–L4`):** stream messages `{}`, L2 draft cells `{}`, L4 actions `{}`\n\n",
                self.dialog4.stream.len(),
                self.dialog4.cells.len(),
                self.dialog4.actions.len()
            ));
            if !self.trust.actors.is_empty() {
                md.push_str("| Actor | Kind | Role | Ed25519 PubKey | Status |\n| --- | --- | --- | --- | --- |\n");
                for a in self.trust.actors.values() {
                    md.push_str(&format!(
                        "| `{}` | `{}` | `{}` | `{}...` | {} |\n",
                        a.actor_id,
                        a.kind.as_str(),
                        a.role.as_str(),
                        &a.public_key_hex[..16.min(a.public_key_hex.len())],
                        if a.revoked { "REVOKED" } else { "ACTIVE" }
                    ));
                }
                md.push('\n');
            }
        }

        // Deterministic SHA-256 digest & optional Ed25519 signature over the Markdown specification.
        let doc_sha256 = sha256_hex(md.as_bytes());
        let (signer_id, signer_pubkey_hex, signature_hex) =
            if let Some(ref seed_hex) = opts.signing_seed_hex {
                let kp = Ed25519Keypair::from_seed_hex(seed_hex).map_err(|e| {
                    AbrialError::TrustViolation {
                        code: "INVALID_SIGNING_SEED".to_string(),
                        message: format!("Invalid Ed25519 seed for living docs: {e}"),
                    }
                })?;
                let sig = kp.sign_hex(doc_sha256.as_bytes());
                (
                    Some(
                        opts.signer_id
                            .clone()
                            .unwrap_or_else(|| "living_docs".to_string()),
                    ),
                    Some(kp.public_key_hex()),
                    Some(sig),
                )
            } else {
                (None, None, None)
            };

        md.push_str("---\n\n");
        md.push_str(&format!("- **Document SHA-256:** `{doc_sha256}`\n"));
        if let Some(ref pk) = signer_pubkey_hex {
            md.push_str(&format!("- **Ed25519 Signer PubKey:** `{pk}`\n"));
        }
        if let Some(ref sig) = signature_hex {
            md.push_str(&format!("- **Ed25519 Signature:** `{sig}`\n"));
        }

        // ---------------------------------------------------------------------
        // 2. Build Self-Contained Zero-CDN HTML5 Portal (strictly HTML-escaped!)
        // ---------------------------------------------------------------------
        let mut html = String::new();
        html.push_str("<!doctype html>\n<html lang=\"");
        html.push_str(&locale);
        html.push_str("\">\n<head>\n<meta charset=\"utf-8\"/>\n<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"/>\n<title>");
        html.push_str(&html_escape(&title));
        html.push_str("</title>\n<style>\n");
        html.push_str("body{font-family:system-ui,-apple-system,Segoe UI,sans-serif;background:#0f172a;color:#e2e8f0;margin:0;padding:24px;line-height:1.55}\n");
        html.push_str(".wrap{max-width:1040px;margin:0 auto}h1{margin:0 0 8px;color:#f8fafc}h2{margin:26px 0 10px;border-bottom:1px solid #334155;padding-bottom:6px;color:#38bdf8}h3{color:#f1f5f9}\n");
        html.push_str(".kpi-grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(150px,1fr));gap:10px;margin:14px 0}.kpi{background:#1e293b;border:1px solid #334155;border-radius:8px;padding:10px 12px}.kpi b{display:block;font-size:1.2rem;color:#f8fafc}\n");
        html.push_str("table{width:100%;border-collapse:collapse;margin:10px 0 18px;font-size:.88rem}th,td{border:1px solid #334155;padding:7px 9px;text-align:left}th{background:#1e293b;color:#cbd5e1}\n");
        html.push_str("pre{background:#020617;border:1px solid #334155;border-radius:8px;padding:10px 12px;overflow-x:auto;font-size:.83rem;color:#93c5fd}code{font-family:ui-monospace,Consolas,monospace;color:#7dd3fc}\n");
        html.push_str(".card{background:#1e293b;border:1px solid #334155;border-radius:10px;padding:12px 14px;margin-bottom:12px}.badge{display:inline-block;padding:2px 8px;border-radius:99px;font-size:.76rem;font-weight:700;background:#15803d;color:#fff}.badge.warn{background:#b45309}\n");
        html.push_str(".footer{margin-top:26px;padding-top:12px;border-top:1px solid #334155;font-size:.82rem;color:#94a3b8;word-break:break-all}\n");
        html.push_str("</style>\n</head>\n<body>\n<div class=\"wrap\">\n");
        html.push_str(&format!("<h1>{}</h1>\n", html_escape(&title)));
        html.push_str(&format!(
            "<div class=\"kpi-grid\"><div class=\"kpi\"><span>Classes</span><b>{}</b></div><div class=\"kpi\"><span>Links</span><b>{}</b></div><div class=\"kpi\"><span>Facts</span><b>{}</b></div><div class=\"kpi\"><span>Rules / VR</span><b>{} / {}</b></div><div class=\"kpi\"><span>:TEST</span><b>{}/{}</b></div><div class=\"kpi\"><span>Ed25519 Trust</span><b>{}</b></div></div>\n",
            stats.user_classes,
            stats.user_links,
            stats.user_facts,
            stats.rules,
            stats.associations,
            tests_report.passed,
            tests_report.total,
            if trust_check.valid { "VALID" } else { "TAMPERED" }
        ));

        // HTML Section 2: Classes & Links
        html.push_str(if is_ru {
            "<h2>Онтология и схема (Nucleo)</h2>\n"
        } else {
            "<h2>Ontology &amp; Schema (Nucleo)</h2>\n"
        });
        if !user_classes.is_empty() {
            html.push_str("<table><thead><tr><th>CLASS</th><th>CATEG</th><th>ISA</th><th>GENLK</th></tr></thead><tbody>\n");
            for c in &user_classes {
                let isa: Vec<String> = c
                    .parents
                    .iter()
                    .filter_map(|pid| self.class_def(*pid).map(|p| p.name.clone()))
                    .collect();
                html.push_str(&format!(
                    "<tr><td><code>{}</code></td><td>{}</td><td>{}</td><td>{}</td></tr>\n",
                    html_escape(&c.name),
                    html_escape(c.categ.as_str()),
                    html_escape(&if isa.is_empty() {
                        "—".to_string()
                    } else {
                        isa.join(", ")
                    }),
                    html_escape(c.genlk_name.as_deref().unwrap_or("—"))
                ));
            }
            html.push_str("</tbody></table>\n");
        }
        if !user_links.is_empty() {
            html.push_str("<table><thead><tr><th>LINK</th><th>Type</th><th>Aspects</th></tr></thead><tbody>\n");
            for l in &user_links {
                let asps: Vec<String> = l
                    .aspects
                    .iter()
                    .map(|a| format!("{}:{}", a.name, a.form.format_ddl()))
                    .collect();
                html.push_str(&format!(
                    "<tr><td><code>{}</code></td><td>{}</td><td><code>{}</code></td></tr>\n",
                    html_escape(&l.name),
                    html_escape(l.ltype.as_str()),
                    html_escape(&asps.join(", "))
                ));
            }
            html.push_str("</tbody></table>\n");
        }

        // HTML Section 3: Rules & VR
        html.push_str(if is_ru {
            "<h2>Правила и виртуальные ассоциации</h2>\n"
        } else {
            "<h2>Production Rules &amp; Virtual Associations</h2>\n"
        });
        for df in &dataflows {
            html.push_str("<div class=\"card\">");
            html.push_str(&format!(
                "<h3>{} <span class=\"badge\">{}</span></h3>",
                html_escape(&df.name),
                html_escape(&df.kind.as_str().to_uppercase())
            ));
            html.push_str(&format!(
                "<p>{}</p><pre>{}</pre>",
                html_escape(if is_ru {
                    &df.narrative_ru
                } else {
                    &df.narrative_en
                }),
                html_escape(&df.canonical_ddl)
            ));
            if opts.include_mermaid {
                html.push_str(&format!(
                    "<details><summary>Mermaid Dataflow</summary><pre>{}</pre></details>",
                    html_escape(&df.mermaid_flowchart)
                ));
            }
            html.push_str("</div>\n");
        }

        // HTML Section 4: Matrix <-> Graph Coverage
        if let Some(ref proj) = matrix_proj {
            html.push_str(if is_ru {
                "<h2>Покрытие Matrix &harr; Graph и первоисточники</h2>\n"
            } else {
                "<h2>Matrix &harr; Graph Coverage &amp; Source Anchors</h2>\n"
            });
            html.push_str(&format!(
                "<p>Slice <code>{} &times; {}</code> &middot; Direct: <b>{}</b> &middot; Derived: <b>{}</b> &middot; Coverage: <b>{}</b></p>\n",
                html_escape(&proj.row_class),
                html_escape(&proj.col_class),
                proj.denominator.direct_count,
                proj.denominator.derived_count,
                html_escape(&proj.denominator.coverage_summary)
            ));
            if !proj.edges.is_empty() {
                html.push_str("<table><thead><tr><th>From</th><th>To</th><th>Relation</th><th>Kind</th><th>Status</th><th>Anchors</th></tr></thead><tbody>\n");
                for e in proj.edges.iter().take(40) {
                    let anc: Vec<String> = e
                        .sources
                        .iter()
                        .map(|s| format!("{}::{}", s.file, s.anchor))
                        .collect();
                    html.push_str(&format!(
                        "<tr><td><code>{}</code></td><td><code>{}</code></td><td><code>{}</code></td><td>{}</td><td>{}</td><td>{}</td></tr>\n",
                        html_escape(&e.from_label),
                        html_escape(&e.to_label),
                        html_escape(&e.relation),
                        html_escape(e.kind.as_str()),
                        html_escape(e.status.as_str()),
                        html_escape(&if anc.is_empty() { "—".to_string() } else { anc.join("; ") })
                    ));
                }
                html.push_str("</tbody></table>\n");
            }
        }

        // HTML Section 5: Trust Appendix & Footer
        if opts.include_trust_appendix {
            html.push_str(if is_ru {
                "<h2>Крипто-приложение (Ed25519 Trust)</h2>\n"
            } else {
                "<h2>Cryptographic Trust Appendix (Ed25519)</h2>\n"
            });
            html.push_str(&format!(
                "<p>TrustLedger: <span class=\"badge{}\">{}</span> &middot; Valid signatures: <b>{}</b> &middot; Head: <code>{}</code></p>\n",
                if trust_check.valid { "" } else { " warn" },
                if trust_check.valid { "VALID" } else { "TAMPERED" },
                trust_check.valid_signatures,
                html_escape(&trust_check.head_hash)
            ));
        }

        html.push_str(&format!(
            "<div class=\"footer\"><div><b>Document SHA-256:</b> <code>{}</code></div>",
            html_escape(&doc_sha256)
        ));
        if let Some(ref sig) = signature_hex {
            html.push_str(&format!(
                "<div><b>Ed25519 Signature ({}):</b> <code>{}</code></div>",
                html_escape(signer_id.as_deref().unwrap_or("signer")),
                html_escape(sig)
            ));
        }
        html.push_str("</div>\n</div>\n</body>\n</html>\n");

        Ok(LivingDocReport {
            title,
            locale,
            generated_at: opts.generated_at,
            classes_count: stats.user_classes,
            links_count: stats.user_links,
            facts_count: stats.user_facts,
            rules_count: stats.rules,
            associations_count: stats.associations,
            tests_passed: tests_report.passed,
            tests_total: tests_report.total,
            stratified: analysis.stratified,
            trust_valid: trust_check.valid,
            trust_signatures: trust_check.valid_signatures,
            doc_sha256,
            signer_id,
            signer_pubkey_hex,
            signature_hex,
            markdown: md,
            html,
        })
    }
}
