import React, { useCallback, useEffect, useState } from 'react';
import {
  abrialApi,
  PipelineRunResponse,
  PipelineSpec,
} from '../api/client';

interface PipelineMacroPanelProps {
  kbId: string;
  revision?: number;
  onWorkspaceMutated?: () => void;
}

function downloadTextFile(filename: string, content: string, mime: string) {
  const blob = new Blob([content], { type: mime });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  a.click();
  URL.revokeObjectURL(url);
}

const PipelineMacroPanel: React.FC<PipelineMacroPanelProps> = ({
  kbId,
  revision,
  onWorkspaceMutated,
}) => {
  const [presets, setPresets] = useState<PipelineSpec[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [customJson, setCustomJson] = useState('');
  const [runResult, setRunResult] = useState<PipelineRunResponse | null>(null);

  const loadPresets = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const res = await abrialApi.getPipelinePresets();
      setPresets(res.pipelines);
      if (res.pipelines.length > 0) {
        setCustomJson((prev) => prev || JSON.stringify(res.pipelines[0], null, 2));
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Не удалось загрузить демо-конвейеры');
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadPresets();
  }, [loadPresets]);

  const handleRunPreset = async (pipelineId: string, dryRun: boolean) => {
    if (!kbId) return;
    setBusyId(`${pipelineId}:${dryRun ? 'dry' : 'apply'}`);
    setError(null);
    try {
      const res = await abrialApi.runPipeline(
        kbId,
        { pipeline_id: pipelineId, dry_run: dryRun },
        revision,
      );
      setRunResult(res);
      if (!dryRun && res.report.mutated_kb) {
        onWorkspaceMutated?.();
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Ошибка выполнения конвейера');
    } finally {
      setBusyId(null);
    }
  };

  const handleRunCustom = async (dryRun: boolean) => {
    if (!kbId || !customJson.trim()) return;
    let parsed: unknown;
    try {
      parsed = JSON.parse(customJson);
    } catch {
      setError('Некорректный JSON документа abrial-pipeline-v1');
      return;
    }
    setBusyId(dryRun ? 'custom:dry' : 'custom:apply');
    setError(null);
    try {
      const res = await abrialApi.runPipeline(
        kbId,
        { pipeline: parsed, dry_run: dryRun },
        revision,
      );
      setRunResult(res);
      if (!dryRun && res.report.mutated_kb) {
        onWorkspaceMutated?.();
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Ошибка выполнения пользовательского конвейера');
    } finally {
      setBusyId(null);
    }
  };

  const handleUploadPipelineFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    try {
      const text = await file.text();
      setCustomJson(text);
      setError(null);
    } catch {
      setError('Не удалось прочитать файл .pipeline.json');
    } finally {
      e.target.value = '';
    }
  };

  return (
    <div className="stack-md">
      <div
        className="card"
        style={{
          borderLeft: '4px solid #22c55e',
          background: 'rgba(34, 197, 94, 0.08)',
          padding: '10px 14px',
        }}
      >
        <strong>4-стадийный Макрос-Конвейер (<code>abrial-pipeline-v1</code> · Stage 16):</strong>{' '}
        один переносимый документ объединяет все 4 стадии (<code>grep-ast</code> →{' '}
        <code>ast-grep</code> → <strong>Матрица</strong> → <strong>Граф + Drift</strong>) и
        финальный <strong>Abris 1 Macro</strong>, который собирает готовый отчёт (Markdown + HTML5 +
        SHA-256) в один клик.
      </div>

      {error && <div className="error inline-alert">{error}</div>}

      {/* Built-in 3 demo pipeline scenarios */}
      <div className="card stack-sm">
        <div className="section-toolbar">
          <h3>Предустановленные демо-сценарии ({presets.length})</h3>
          <button
            type="button"
            className="btn-secondary"
            disabled={loading}
            onClick={() => void loadPresets()}
          >
            {loading ? 'Загрузка...' : 'Обновить сценарии'}
          </button>
        </div>

        <div
          style={{
            display: 'grid',
            gridTemplateColumns: 'repeat(auto-fit, minmax(300px, 1fr))',
            gap: 12,
          }}
        >
          {presets.map((p) => (
            <div
              key={p.pipeline_id}
              className="card stack-sm"
              style={{ padding: '12px 14px', border: '1px solid rgba(148,163,184,0.28)' }}
            >
              <div className="section-toolbar">
                <strong>{p.title}</strong>
                <span className="badge">{p.steps.length} шагов</span>
              </div>
              <div className="muted-note">
                <code>{p.pipeline_id}</code> · домен: <strong>{p.domain}</strong>
              </div>
              <p style={{ margin: 0, fontSize: '0.88rem' }}>{p.description}</p>
              <div className="pill-actions" style={{ flexWrap: 'wrap' }}>
                {p.steps.map((s) => (
                  <span key={s.id} className="rev-pill" title={`${s.op}: ${s.title}`}>
                    {s.stage_label}
                  </span>
                ))}
              </div>
              <div className="pill-actions" style={{ flexWrap: 'wrap' }}>
                <button
                  type="button"
                  className="btn-secondary"
                  disabled={!kbId || busyId !== null}
                  onClick={() => void handleRunPreset(p.pipeline_id, true)}
                >
                  {busyId === `${p.pipeline_id}:dry` ? 'Прогон...' : 'Dry-Run (4 стадии)'}
                </button>
                <button
                  type="button"
                  disabled={!kbId || busyId !== null}
                  onClick={() => void handleRunPreset(p.pipeline_id, false)}
                >
                  {busyId === `${p.pipeline_id}:apply` ? 'Выполнение...' : 'Запустить в KB'}
                </button>
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={() => setCustomJson(JSON.stringify(p, null, 2))}
                >
                  Открыть JSON
                </button>
              </div>
            </div>
          ))}
        </div>
      </div>

      {/* Execution timeline & compiled document report */}
      {runResult && (
        <div className="card stack-sm" aria-label="Результаты выполнения конвейера">
          <div className="section-toolbar">
            <div>
              <h3>
                Итог конвейера: {runResult.report.title} (rev #{runResult.revision})
              </h3>
              <div className="muted-note">
                <code>{runResult.report.pipeline_id}</code> ·{' '}
                {runResult.dry_run ? 'Dry-Run (без записи в KB)' : 'Применено в KB + WAL'} ·
                SHA-256: <code>{runResult.report.report_sha256.slice(0, 16)}…</code>
              </div>
            </div>
            <div className="pill-actions" style={{ flexWrap: 'wrap' }}>
              <span className="badge">
                OK: {runResult.report.steps_ok} · WARN: {runResult.report.steps_warn} · ERR:{' '}
                {runResult.report.steps_error}
              </span>
              <button
                type="button"
                className="btn-secondary"
                onClick={() =>
                  downloadTextFile(
                    `${runResult.report.pipeline_id}-report.md`,
                    runResult.report.compiled_markdown,
                    'text/markdown;charset=utf-8',
                  )
                }
              >
                Скачать Markdown (.md)
              </button>
              <button
                type="button"
                className="btn-secondary"
                onClick={() =>
                  downloadTextFile(
                    `${runResult.report.pipeline_id}-report.html`,
                    runResult.report.compiled_html,
                    'text/html;charset=utf-8',
                  )
                }
              >
                Скачать HTML5 (.html)
              </button>
            </div>
          </div>

          {runResult.report.recommended_matrix_row_class && (
            <div className="muted-note">
              Рекомендуемые оси в <strong>Matrix ↔ Graph</strong> (<code>/matrix-graph</code>):{' '}
              <code>
                {runResult.report.recommended_matrix_row_class} ×{' '}
                {runResult.report.recommended_matrix_col_class ??
                  runResult.report.recommended_matrix_row_class}
              </code>
            </div>
          )}

          <div className="stack-sm">
            {runResult.report.steps.map((st, idx) => {
              const border =
                st.status === 'ok'
                  ? '#22c55e'
                  : st.status === 'warn'
                    ? '#f59e0b'
                    : '#ef4444';
              return (
                <div
                  key={`${st.id}-${idx}`}
                  className="card stack-sm"
                  style={{ borderLeft: `4px solid ${border}`, padding: '10px 14px' }}
                >
                  <div className="section-toolbar">
                    <strong>
                      {idx + 1}. [{st.stage_label}] {st.title}
                    </strong>
                    <span className="badge">
                      {st.op} · {st.status.toUpperCase()}
                    </span>
                  </div>
                  <div>{st.summary}</div>
                  {Object.keys(st.metrics).length > 0 && (
                    <div className="pill-actions" style={{ flexWrap: 'wrap' }}>
                      {Object.entries(st.metrics).map(([k, v]) => (
                        <span key={k} className="rev-pill">
                          {k}: {v}
                        </span>
                      ))}
                    </div>
                  )}
                  {st.preview_text && (
                    <pre className="code-block" style={{ marginTop: 4 }}>
                      {st.preview_text}
                    </pre>
                  )}
                </div>
              );
            })}
          </div>

          {runResult.report.macro_output && (
            <div
              className="card stack-sm"
              style={{ borderLeft: '4px solid #38bdf8', padding: '12px 14px' }}
            >
              <h4>Итоговый документ (Abris 1 Macro Output)</h4>
              <pre className="code-block">{runResult.report.macro_output}</pre>
            </div>
          )}
        </div>
      )}

      {/* Editable portable `.pipeline.json` document */}
      <div className="card stack-sm">
        <div className="section-toolbar">
          <h3>Редактор документа-конвейера (<code>abrial-pipeline-v1</code>)</h3>
          <div className="pill-actions">
            <label className="file-upload-btn">
              Загрузить .pipeline.json
              <input
                type="file"
                aria-label="Загрузить файл конвейера"
                accept=".json,.pipeline.json"
                onChange={(e) => void handleUploadPipelineFile(e)}
              />
            </label>
            <button
              type="button"
              className="btn-secondary"
              disabled={!customJson.trim()}
              onClick={() =>
                downloadTextFile(
                  'abrial-4stage.pipeline.json',
                  customJson,
                  'application/json;charset=utf-8',
                )
              }
            >
              Скачать .pipeline.json
            </button>
          </div>
        </div>
        <textarea
          rows={10}
          className="code-textarea"
          aria-label="JSON документа конвейера abrial-pipeline-v1"
          value={customJson}
          onChange={(e) => setCustomJson(e.target.value)}
        />
        <div className="pill-actions">
          <button
            type="button"
            className="btn-secondary"
            disabled={!kbId || !customJson.trim() || busyId !== null}
            onClick={() => void handleRunCustom(true)}
          >
            Dry-Run документа
          </button>
          <button
            type="button"
            disabled={!kbId || !customJson.trim() || busyId !== null}
            onClick={() => void handleRunCustom(false)}
          >
            Выполнить документ в KB
          </button>
        </div>
      </div>
    </div>
  );
};

export default PipelineMacroPanel;
