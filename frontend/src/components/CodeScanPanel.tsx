import React, { useState } from 'react';
import {
  abrialApi,
  CodeFileInput,
  CodeGrepScopeReport,
  CodeScanIngestResponse,
  StructuralScanReport,
} from '../api/client';

interface CodeScanPanelProps {
  kbId: string;
  revision?: number;
  onWorkspaceMutated?: () => void;
}

const POLYGLOT_PRESETS: Record<
  string,
  { label: string; pattern: string; customPattern: string; files: CodeFileInput[] }
> = {
  polyglot: {
    label: 'Kotlin + Go (REST → Kafka + Javadoc FP)',
    pattern: '@GetMapping|@PostMapping|router\\.GET|KafkaTemplate|Subscribe',
    customPattern: '',
    files: [
      {
        path: 'OrdersController.kt',
        language: 'kotlin',
        content: `package com.ecom.orders

import org.springframework.web.bind.annotation.*

/**
 * Legacy docs: do NOT match @GetMapping("/fake-javadoc")
 * Also ignore kafkaTemplate.send("fake.topic", payload)
 */
@RestController
class OrdersController(private val kafkaTemplate: KafkaTemplate<String, String>) {
    val helpNote = "use @PostMapping(\\"/fake-string\\") for testing"

    @PostMapping("/api/v1/orders")
    fun createOrder(req: OrderReq): String {
        kafkaTemplate.send("orders.created", req.id)
        return "ok"
    }
}
`,
      },
      {
        path: 'billing_worker.go',
        language: 'go',
        content: `package billing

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
`,
      },
    ],
  },
  php: {
    label: 'PHP (Laravel + Symfony #[Route] + Kafka)',
    pattern: 'Route::|#\\[Route|KafkaProducer',
    customPattern: '',
    files: [
      {
        path: 'routes/api.php',
        language: 'php',
        content: `<?php
# Comment with Route::get('/fake', 'Fake')
Route::post('/api/v1/checkout', [CheckoutController::class, 'submit']);

#[Route('/api/v1/status')]
function statusAction() {
    KafkaProducer::send('checkout.done', $payload);
}
`,
      },
    ],
  },
  macros: {
    label: 'Ruby Rails + Elixir Macros (Metaprogramming)',
    pattern: 'resources|get |KafkaConsumer',
    customPattern: '',
    files: [
      {
        path: 'config/routes.rb',
        language: 'ruby',
        content: `Rails.application.routes.draw do
  # get "/commented", to: "fake#index"
  resources :orders
  get "/health", to: "health#show"
end
`,
      },
      {
        path: 'lib/orders_consumer.ex',
        language: 'elixir',
        content: `defmodule MyApp.OrdersConsumer do
  use MyApp.KafkaConsumer, topic: "orders.created"
  get "/api/v1/ping", PingController, :index
end
`,
      },
    ],
  },
};

const CodeScanPanel: React.FC<CodeScanPanelProps> = ({ kbId, revision, onWorkspaceMutated }) => {
  const [files, setFiles] = useState<CodeFileInput[]>(POLYGLOT_PRESETS.polyglot.files);
  const [selectedFileIdx, setSelectedFileIdx] = useState(0);

  // Stage 1: Wide Scope-Grep
  const [grepPattern, setGrepPattern] = useState(POLYGLOT_PRESETS.polyglot.pattern);
  const [ignoreCase, setIgnoreCase] = useState(false);
  const [excludeComments, setExcludeComments] = useState(false);
  const [stage1Result, setStage1Result] = useState<CodeGrepScopeReport | null>(null);

  // Stage 2: Structural Capture
  const [customPattern, setCustomPattern] = useState('');
  const [insideScope, setInsideScope] = useState<'any' | 'function' | 'class'>('any');
  const [stage2Result, setStage2Result] = useState<StructuralScanReport | null>(null);

  // Stage 3: KB Ingestion
  const [ingestMode, setIngestMode] = useState<'draft_l2' | 'assert_direct'>('draft_l2');
  const [version, setVersion] = useState('v1');
  const [stage3Result, setStage3Result] = useState<CodeScanIngestResponse | null>(null);

  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const currentFile = files[selectedFileIdx] ?? files[0];

  const applyPreset = (key: keyof typeof POLYGLOT_PRESETS) => {
    const p = POLYGLOT_PRESETS[key];
    setFiles(p.files.map((f) => ({ ...f })));
    setSelectedFileIdx(0);
    setGrepPattern(p.pattern);
    setCustomPattern(p.customPattern);
    setStage1Result(null);
    setStage2Result(null);
    setStage3Result(null);
    setError(null);
  };

  const handleUploadCodeFiles = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const picked = e.target.files;
    if (!picked || picked.length === 0) return;
    try {
      const loaded: CodeFileInput[] = [];
      for (let i = 0; i < picked.length; i += 1) {
        const file = picked[i];
        loaded.push({
          path: file.name,
          content: await file.text(),
          language: 'auto',
        });
      }
      setFiles(loaded);
      setSelectedFileIdx(0);
      setStage1Result(null);
      setStage2Result(null);
      setStage3Result(null);
      setError(null);
    } catch {
      setError('Не удалось прочитать выбранные файлы исходного кода');
    } finally {
      e.target.value = '';
    }
  };

  const updateCurrentFile = (patch: Partial<CodeFileInput>) => {
    setFiles((prev) =>
      prev.map((item, idx) => (idx === selectedFileIdx ? { ...item, ...patch } : item)),
    );
  };

  const handleAddEmptyFile = () => {
    setFiles((prev) => [
      ...prev,
      {
        path: `service_${prev.length + 1}.go`,
        language: 'auto',
        content: 'package svc\n',
      },
    ]);
    setSelectedFileIdx(files.length);
  };

  const handleRemoveCurrentFile = () => {
    if (files.length <= 1) return;
    setFiles((prev) => prev.filter((_, idx) => idx !== selectedFileIdx));
    setSelectedFileIdx(0);
  };

  const runStage1 = async () => {
    if (!grepPattern.trim() || files.length === 0) return;
    setBusy('stage1');
    setError(null);
    try {
      const res = await abrialApi.codeGrepScope({
        pattern: grepPattern.trim(),
        files,
        ignore_case: ignoreCase,
        exclude_comments: excludeComments,
      });
      setStage1Result(res);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Ошибка Стадии 1 (Scope-Grep)');
    } finally {
      setBusy(null);
    }
  };

  const runStage2 = async () => {
    if (files.length === 0) return;
    setBusy('stage2');
    setError(null);
    try {
      const res = await abrialApi.codeStructuralMatch({
        files,
        custom_pattern: customPattern.trim() || undefined,
        inside_scope: insideScope,
      });
      setStage2Result(res);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Ошибка Стадии 2 (Structural Capture)');
    } finally {
      setBusy(null);
    }
  };

  const runStage3 = async () => {
    if (!kbId || files.length === 0) return;
    setBusy('stage3');
    setError(null);
    try {
      const res = await abrialApi.ingestCodeScan(
        kbId,
        {
          files,
          version: version.trim() || 'v1',
          mode: ingestMode,
          check_anchor_impact: true,
          custom_pattern: customPattern.trim() || undefined,
          inside_scope: insideScope,
        },
        revision,
      );
      setStage3Result(res);
      setStage2Result(res.report.scan);
      onWorkspaceMutated?.();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Ошибка Стадии 3 (Загрузка кода в KB)');
    } finally {
      setBusy(null);
    }
  };

  return (
    <div className="stack-md">
      <div
        className="card"
        style={{
          borderLeft: '4px solid #a855f7',
          background: 'rgba(168, 85, 247, 0.08)',
          padding: '10px 14px',
        }}
      >
        <strong>Двухстадийный Reverse-Engineering пайплайн (Stage 15):</strong>{' '}
        <strong>Стадия 1 (Scope-Grep)</strong> находит файлы и строит иерархический контекст{' '}
        <code>│ / █ / ⋮</code>, подсвечивая ложные срабатывания в комментариях;{' '}
        <strong>Стадия 2 (Structural Capture)</strong> отфильтровывает комментарии/строки,
        захватывает переменные (<code>$METHOD</code>, <code>$PATH</code>, <code>$HANDLER</code>,{' '}
        <code>$TOPIC</code>) и предупреждает о макросах/циклах;{' '}
        <strong>Стадия 3</strong> записывает якоря <code>CodeSourceAnchor</code> и сквозную
        виртуальную связь <code>CodeEventFlow</code> в Abrial KB.
      </div>

      {error && <div className="error inline-alert">{error}</div>}

      {/* Source files editor */}
      <div className="card stack-sm">
        <div className="section-toolbar">
          <h3>Исходные файлы для анализа ({files.length})</h3>
          <div className="pill-actions" style={{ flexWrap: 'wrap' }}>
            <label className="file-upload-btn">
              Загрузить код (.go/.kt/.php/.rb/.ex/.rs/.ts/.py)
              <input
                type="file"
                multiple
                aria-label="Загрузить файлы исходного кода"
                accept=".go,.kt,.kts,.php,.rb,.ex,.exs,.rs,.ts,.tsx,.js,.py"
                onChange={(e) => void handleUploadCodeFiles(e)}
              />
            </label>
            <button
              type="button"
              className="btn-secondary"
              onClick={() => applyPreset('polyglot')}
            >
              Kotlin + Go
            </button>
            <button type="button" className="btn-secondary" onClick={() => applyPreset('php')}>
              PHP + Kafka
            </button>
            <button type="button" className="btn-secondary" onClick={() => applyPreset('macros')}>
              Ruby + Elixir
            </button>
          </div>
        </div>

        <div className="pill-actions" style={{ flexWrap: 'wrap' }}>
          {files.map((f, idx) => (
            <button
              key={`${f.path}-${idx}`}
              type="button"
              className={idx === selectedFileIdx ? '' : 'btn-secondary'}
              onClick={() => setSelectedFileIdx(idx)}
            >
              {f.path}
            </button>
          ))}
          <button type="button" className="btn-secondary" onClick={handleAddEmptyFile}>
            + Файл
          </button>
          {files.length > 1 && (
            <button
              type="button"
              className="btn-secondary"
              onClick={handleRemoveCurrentFile}
            >
              Удалить файл
            </button>
          )}
        </div>

        {currentFile && (
          <div className="stack-sm">
            <div className="create-kb-fields">
              <label>
                Путь к файлу
                <input
                  type="text"
                  value={currentFile.path}
                  onChange={(e) => updateCurrentFile({ path: e.target.value })}
                />
              </label>
              <label>
                Язык
                <select
                  aria-label="Язык исходного файла"
                  value={currentFile.language ?? 'auto'}
                  onChange={(e) => updateCurrentFile({ language: e.target.value })}
                >
                  <option value="auto">Auto-detect</option>
                  <option value="go">Go</option>
                  <option value="kotlin">Kotlin / Java</option>
                  <option value="php">PHP</option>
                  <option value="ruby">Ruby</option>
                  <option value="elixir">Elixir</option>
                  <option value="rust">Rust</option>
                  <option value="typescript">TypeScript / JS</option>
                  <option value="python">Python</option>
                </select>
              </label>
            </div>
            <textarea
              rows={9}
              className="code-textarea"
              aria-label="Исходный код файла"
              value={currentFile.content}
              onChange={(e) => updateCurrentFile({ content: e.target.value })}
            />
          </div>
        )}
      </div>

      {/* Stage 1: Wide Scope-Grep */}
      <div className="card stack-sm">
        <h3>Стадия 1 — Wide Scope-Grep (zero-dep grep-ast)</h3>
        <div className="create-kb-fields">
          <label style={{ flex: 2 }}>
            Паттерн (поддержка <code>|</code> и <code>.*</code>)
            <input
              type="text"
              aria-label="Паттерн Scope-Grep"
              value={grepPattern}
              onChange={(e) => setGrepPattern(e.target.value)}
            />
          </label>
          <label className="checkbox-label">
            <input
              type="checkbox"
              checked={ignoreCase}
              onChange={(e) => setIgnoreCase(e.target.checked)}
            />
            Ignore case
          </label>
          <label className="checkbox-label">
            <input
              type="checkbox"
              checked={excludeComments}
              onChange={(e) => setExcludeComments(e.target.checked)}
            />
            Исключить комментарии на Стадии 1
          </label>
        </div>
        <div className="pill-actions">
          <button
            type="button"
            disabled={busy !== null || !grepPattern.trim()}
            onClick={() => void runStage1()}
          >
            {busy === 'stage1' ? 'Поиск...' : 'Стадия 1: Scope-Grep'}
          </button>
        </div>

        {stage1Result && (
          <div className="stack-sm">
            <div className="pill-actions" style={{ flexWrap: 'wrap' }}>
              <span className="rev-pill">
                Файлов: {stage1Result.files_matched}/{stage1Result.files_scanned}
              </span>
              <span className="rev-pill">Строк совпадений: {stage1Result.total_hit_lines}</span>
              <span
                className="rev-pill"
                style={{
                  borderColor:
                    stage1Result.false_positive_comment_hits > 0 ? '#f59e0b' : undefined,
                }}
              >
                Попаданий в комментарии/строки (FP): {stage1Result.false_positive_comment_hits}
              </span>
            </div>
            {stage1Result.matches.map((m) => (
              <div key={m.path} className="card" style={{ padding: '8px 12px' }}>
                <div className="section-toolbar">
                  <strong>
                    {m.path} ({m.language})
                  </strong>
                  <span className="muted-note">
                    Скоупы: {m.enclosing_scopes.join(', ') || 'top_level'}
                    {m.comment_only_lines.length > 0
                      ? ` · FP-строки: L${m.comment_only_lines.join(', L')}`
                      : ''}
                  </span>
                </div>
                <pre className="code-block" style={{ marginTop: 6 }}>
                  {m.rendered_context}
                </pre>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* Stage 2 & Stage 3: Structural Capture + KB Ingest */}
      <div className="card stack-sm">
        <h3>Стадия 2 и 3 — Structural Capture (ast-grep) + Загрузка в Abrial KB</h3>
        <div className="create-kb-fields">
          <label style={{ flex: 2 }}>
            Кастомный структурный паттерн <code>$VAR</code> (пусто = встроенные правила 8 языков)
            <input
              type="text"
              aria-label="Кастомный паттерн $VAR"
              value={customPattern}
              onChange={(e) => setCustomPattern(e.target.value)}
              placeholder="Например: $ROUTER.GET($PATH, $HANDLER)"
            />
          </label>
          <label>
            Ограничение скоупа (inside)
            <select
              aria-label="Ограничение скоупа"
              value={insideScope}
              onChange={(e) => setInsideScope(e.target.value as 'any' | 'function' | 'class')}
            >
              <option value="any">Любой скоуп</option>
              <option value="function">Внутри функции/метода</option>
              <option value="class">Внутри класса/модуля</option>
            </select>
          </label>
          <label>
            Режим записи в KB (Стадия 3)
            <select
              aria-label="Режим загрузки кода в KB"
              value={ingestMode}
              onChange={(e) => setIngestMode(e.target.value as 'draft_l2' | 'assert_direct')}
            >
              <option value="draft_l2">L2 Machine Drafts (безопасный)</option>
              <option value="assert_direct">Прямой (status=extracted_code + VIRT)</option>
            </select>
          </label>
          <label>
            Версия
            <input
              type="text"
              value={version}
              onChange={(e) => setVersion(e.target.value)}
            />
          </label>
        </div>

        <div className="pill-actions">
          <button
            type="button"
            className="btn-secondary"
            disabled={busy !== null}
            onClick={() => void runStage2()}
          >
            {busy === 'stage2' ? 'Фильтрация...' : 'Стадия 2: Structural Capture'}
          </button>
          <button
            type="button"
            disabled={busy !== null || !kbId}
            onClick={() => void runStage3()}
          >
            {busy === 'stage3' ? 'Загрузка в KB...' : 'Стадия 3: Загрузить в KB'}
          </button>
        </div>

        {stage3Result && (
          <div
            className="card"
            style={{ borderLeft: '4px solid #22c55e', padding: '10px 14px' }}
          >
            <strong>Загружено в KB (rev #{stage3Result.revision}):</strong> режим{' '}
            <code>{stage3Result.report.mode}</code> · L2 Drafts:{' '}
            <strong>{stage3Result.report.planted_l2_count}</strong> · прямых фактов (
            <code>extracted_code</code>):{' '}
            <strong>{stage3Result.report.asserted_facts_count}</strong> · дрейф якорей:{' '}
            <strong>{stage3Result.report.changed_anchors_count}</strong>.
          </div>
        )}

        {stage2Result && (
          <div className="stack-sm">
            <div className="pill-actions" style={{ flexWrap: 'wrap' }}>
              <span className="rev-pill">
                Стадия 1 (сырые): {stage2Result.stage1_raw_candidates}
              </span>
              <span className="rev-pill">
                Стадия 2 (подтверждено): {stage2Result.stage2_confirmed_matches}
              </span>
              <span className="rev-pill">
                Отброшено FP: {stage2Result.rejected_false_positives} (
                {stage2Result.false_positive_reduction_pct}%)
              </span>
              {stage2Result.rag_fallback_recommended && (
                <span className="badge">Рекомендуется RAG fallback (neuro/search)</span>
              )}
            </div>

            {stage2Result.macro_or_dynamic_warnings.length > 0 && (
              <div
                className="error inline-alert"
                style={{
                  background: 'rgba(245, 158, 11, 0.16)',
                  borderColor: '#f59e0b',
                  color: '#fef3c7',
                }}
              >
                <strong>Предупреждения о макросах / динамических маршрутах:</strong>
                <ul style={{ margin: '6px 0 0 18px' }}>
                  {stage2Result.macro_or_dynamic_warnings.map((w, i) => (
                    <li key={i}>{w}</li>
                  ))}
                </ul>
              </div>
            )}

            {stage2Result.matches.length > 0 && (
              <div style={{ overflowX: 'auto' }}>
                <table className="data-table">
                  <thead>
                    <tr>
                      <th>Правило / Категория</th>
                      <th>Файл и строка</th>
                      <th>Скоуп / Anchor</th>
                      <th>Захваченные переменные ($VAR)</th>
                    </tr>
                  </thead>
                  <tbody>
                    {stage2Result.matches.map((m, idx) => (
                      <tr key={`${m.file}-${m.line}-${m.rule_id}-${idx}`}>
                        <td>
                          <code>{m.rule_id}</code>
                          <div className="muted-note">{m.category}</div>
                        </td>
                        <td>
                          <code>
                            {m.file}:L{m.line}
                          </code>
                        </td>
                        <td>
                          <code>{m.enclosing_scope}</code>
                          <div className="muted-note">sha: {m.snippet_sha256}</div>
                        </td>
                        <td>
                          {Object.entries(m.captures).map(([k, v]) => (
                            <span
                              key={k}
                              className="rev-pill"
                              style={{ marginRight: 4, display: 'inline-block', marginBottom: 4 }}
                            >
                              ${k}={v}
                            </span>
                          ))}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
};

export default CodeScanPanel;
