import React, { useCallback, useEffect, useState } from 'react';
import {
  abrialApi,
  ApiError,
  MacroEvalResponse,
  MacroRecord,
  ObjectSummary,
} from '../api/client';

interface MacroStudioProps {
  kbId: string;
  preset: string;
  currentRevision?: number;
  refreshKey?: number;
  onWorkspaceMutated: () => void;
}

interface MacroPreset {
  label: string;
  template: string;
  htmlPreview?: boolean;
}

const COMMON_PRESETS: MacroPreset[] = [
  {
    label: 'OOP ISA Dispatch (Speak)',
    template: `<#FUNC
  Speak="Silence..."
  Class_Speak="Class fallback"
><#MACRO DemoHeader title="Abris 1 Macro Studio">
<h3><#title></h3>
<p>Active classes: <#FORCLASSES><#NAME><#BREAK>, <#/></p>
<#/><#DemoHeader>`,
    htmlPreview: true,
  },
  {
    label: 'SCAN (AS=REC & AS=WORDS)',
    template: `Sorted REC scan:
<#SCAN TEXT=("z=last" \\ "a=first" \\ "m=mid" \\ "a=updated") AS=REC>  - <#KEY> => <#VALUE>
<#/>
Words scan:
<#SCAN TEXT="Abrial 3.0, Abris 1; semantic engine!" AS=WORDS>[<#VALUE>]<#BREAK> | <#/>`,
    htmlPreview: false,
  },
  {
    label: 'Schema Docs (FORCLASSES)',
    template: `<table border="1" cellpadding="6" style="border-collapse:collapse;width:100%">
  <tr><th>Class</th><th>Instances</th></tr>
<#FORCLASSES>
  <tr>
    <td><b><#NAME></b></td>
    <td><#FOREACH "NAME\\ITEMS" O=(OBJ)><#NAME><#BREAK>, <#/></td>
  </tr>
<#/>
</table>`,
    htmlPreview: true,
  },
];

const WORKSPACE_PRESETS: Record<string, MacroPreset[]> = {
  family: [
    {
      label: 'VIRT Брат\\Брат Table',
      template: `<h3>Family Brothers (Transparent VIRT Traversal)</h3>
<table border="1" cellpadding="6" style="border-collapse:collapse;width:100%">
  <tr><th>Личность</th><th>Братья (VR)</th><th>Родители</th></tr>
<#FOREACH "NAME\\ITEMS" N="Личность" C="CLASS">
  <tr>
    <td><b><#NAME></b></td>
    <td><#FOREACH "Брат\\Брат" O=(OBJ)><#NAME><#BREAK>, <#/></td>
    <td><#FOREACH "Родитель\\Ребёнок" O=(OBJ)><#NAME><#BREAK>, <#/></td>
  </tr>
<#/>
</table>`,
      htmlPreview: true,
    },
    {
      label: 'PORTION 3-Col Grid',
      template: `<table border="1" cellpadding="6" style="border-collapse:collapse;width:100%">
<#FOREACH "NAME\\ITEMS" N="Личность" C="CLASS">
  <tr>
  <#PORTION 3>
    <td><#GT (OBJ) 0 (NAME) "&nbsp;"></td>
  <#/>
  </tr>
<#/>
</table>`,
      htmlPreview: true,
    },
    ...COMMON_PRESETS,
  ],
  calendar: [
    {
      label: 'Schedule Table (Beg/Len/End)',
      template: `<h3>Calendar Schedule Report</h3>
<table border="1" cellpadding="6" style="border-collapse:collapse;width:100%">
  <tr><th>Work</th><th>Beg</th><th>Len</th><th>End</th></tr>
<#FOREACH "NAME\\ITEMS" N="Work" C="CLASS">
  <tr>
    <td><b><#NAME></b></td>
    <td><#NAME (AT "Beg\\Beg" (OBJ))></td>
    <td><#NAME (AT "Len\\Len" (OBJ))></td>
    <td><#NAME (AT "End\\End" (OBJ))></td>
  </tr>
<#/>
</table>`,
      htmlPreview: true,
    },
    ...COMMON_PRESETS,
  ],
  banking: [
    {
      label: 'Account Balances',
      template: `<h3>Banking Balances</h3>
<ul>
<#FOREACH "NAME\\ITEMS" N="Account" C="CLASS">
  <li><b><#NAME></b>: <#NAME (AT "Balance\\Acc" (OBJ))></li>
<#/>
</ul>`,
      htmlPreview: true,
    },
    ...COMMON_PRESETS,
  ],
  roget: [
    {
      label: 'Top Roget Classes (POS/NUM)',
      template: `First 15 classes in Roget (class1.AB):
<#FOREACH "NAME\\ITEMS" N="CLASS" C="CLASS" POS=1 NUM=15><#NAME><#BREAK>, <#/>`,
      htmlPreview: false,
    },
    ...COMMON_PRESETS,
  ],
};

const MacroStudio: React.FC<MacroStudioProps> = ({
  kbId,
  preset,
  currentRevision,
  refreshKey = 0,
  onWorkspaceMutated,
}) => {
  const examples = WORKSPACE_PRESETS[preset] ?? COMMON_PRESETS;

  const [template, setTemplate] = useState<string>(examples[0]?.template ?? '');
  const [selectedObjId, setSelectedObjId] = useState<string>('');
  const [aspectSpec, setAspectSpec] = useState<string>('');
  const [allowMutations, setAllowMutations] = useState<boolean>(false);
  const [previewMode, setPreviewMode] = useState<'raw' | 'html'>(
    examples[0]?.htmlPreview ? 'html' : 'raw',
  );

  const [objects, setObjects] = useState<ObjectSummary[]>([]);
  const [macros, setMacros] = useState<MacroRecord[]>([]);
  const [saveName, setSaveName] = useState<string>('');

  const [evalResult, setEvalResult] = useState<MacroEvalResponse | null>(null);
  const [isRunning, setIsRunning] = useState<boolean>(false);
  const [isSaving, setIsSaving] = useState<boolean>(false);
  const [error, setError] = useState<{ code: string; message: string } | null>(null);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);

  const loadWorkspaceContext = useCallback(async () => {
    if (!kbId) return;
    try {
      const [objsRes, macrosRes] = await Promise.all([
        abrialApi.listObjects(kbId, { limit: 200 }),
        abrialApi.listMacros(kbId),
      ]);
      setObjects(objsRes.objects);
      setMacros(macrosRes.macros);
    } catch {
      // Keep UI usable even if workspace context list is empty or still loading.
    }
  }, [kbId]);

  useEffect(() => {
    const nextExamples = WORKSPACE_PRESETS[preset] ?? COMMON_PRESETS;
    setTemplate(nextExamples[0]?.template ?? '');
    setPreviewMode(nextExamples[0]?.htmlPreview ? 'html' : 'raw');
    setSelectedObjId('');
    setAspectSpec('');
    setEvalResult(null);
    setError(null);
    setStatusMsg(null);
  }, [kbId, preset]);

  useEffect(() => {
    void loadWorkspaceContext();
  }, [loadWorkspaceContext, refreshKey]);

  const runEval = async (override?: { template?: string; macroName?: string }) => {
    if (!kbId) return;
    const tpl = override?.template ?? template;
    const mname = override?.macroName;
    if (!mname && !tpl.trim()) return;

    setIsRunning(true);
    setError(null);
    setStatusMsg(null);
    try {
      const parsedObjId = selectedObjId ? Number(selectedObjId) : undefined;
      const res = await abrialApi.evalMacro(
        kbId,
        {
          template: mname ? undefined : tpl,
          macro_name: mname,
          object_id: parsedObjId && Number.isFinite(parsedObjId) ? parsedObjId : undefined,
          aspect: aspectSpec.trim() || undefined,
          allow_mutations: allowMutations,
        },
        allowMutations ? currentRevision : undefined,
      );
      setEvalResult(res);
      if (res.mutated) {
        setStatusMsg(`Macro committed DB changes (rev ${res.revision}).`);
        onWorkspaceMutated();
      }
    } catch (err) {
      setEvalResult(null);
      if (err instanceof ApiError) {
        setError({ code: err.code, message: err.message });
      } else {
        setError({
          code: 'MACRO_ERROR',
          message: err instanceof Error ? err.message : 'Macro evaluation failed',
        });
      }
    } finally {
      setIsRunning(false);
    }
  };

  const handleSaveMacro = async (e: React.FormEvent) => {
    e.preventDefault();
    const cleanName = saveName.trim();
    if (!kbId || !cleanName) return;
    setIsSaving(true);
    setError(null);
    setStatusMsg(null);
    try {
      const res = await abrialApi.saveMacro(kbId, cleanName, template, currentRevision);
      setStatusMsg(`Saved MACRO\\${res.macro.name} to database (rev ${res.revision}).`);
      setSaveName('');
      await loadWorkspaceContext();
      onWorkspaceMutated();
    } catch (err) {
      if (err instanceof ApiError) {
        setError({ code: err.code, message: err.message });
      } else {
        setError({
          code: 'SAVE_ERROR',
          message: err instanceof Error ? err.message : 'Failed to save macro',
        });
      }
    } finally {
      setIsSaving(false);
    }
  };

  const handleDeleteMacro = async (name: string) => {
    if (!kbId) return;
    setError(null);
    setStatusMsg(null);
    try {
      const res = await abrialApi.deleteMacro(kbId, name, currentRevision);
      setStatusMsg(`Deleted MACRO\\${res.deleted} (rev ${res.revision}).`);
      await loadWorkspaceContext();
      onWorkspaceMutated();
    } catch (err) {
      if (err instanceof ApiError) {
        setError({ code: err.code, message: err.message });
      } else {
        setError({
          code: 'DELETE_ERROR',
          message: err instanceof Error ? err.message : 'Failed to delete macro',
        });
      }
    }
  };

  if (!kbId) {
    return <div className="empty-state">Select a workspace to run Abris 1 macros.</div>;
  }

  return (
    <div className="macro-studio">
      <div className="macro-studio-main card">
        <div className="panel-header">
          <div>
            <h2>Abris 1 Macro Studio</h2>
            <p className="subtitle">
              Evaluate Abris 1 templates (<code>&lt;#MACRO&gt;</code>, <code>&lt;#FUNC&gt;</code>,{' '}
              <code>SCAN</code>, <code>PORTION</code>, OOP <code>ISA</code> dispatch) directly
              against the live semantic network.
            </p>
          </div>
        </div>

        <div className="preset-pills" aria-label="Macro examples">
          <span className="pill-label">Examples:</span>
          {examples.map((ex) => (
            <button
              key={ex.label}
              type="button"
              className="btn-ghost"
              onClick={() => {
                setTemplate(ex.template);
                setPreviewMode(ex.htmlPreview ? 'html' : 'raw');
                void runEval({ template: ex.template });
              }}
            >
              {ex.label}
            </button>
          ))}
        </div>

        <div className="macro-context-bar">
          <label>
            Current Object (OOP / <code>OBJ</code>)
            <select
              aria-label="Current object context"
              value={selectedObjId}
              onChange={(e) => setSelectedObjId(e.target.value)}
            >
              <option value="">None (global context)</option>
              {objects.map((o) => (
                <option key={o.object_id} value={String(o.object_id)}>
                  {o.display} : {o.class_name} (#{o.object_id})
                </option>
              ))}
            </select>
          </label>
          <label>
            Current Aspect (optional)
            <input
              type="text"
              aria-label="Current aspect context"
              value={aspectSpec}
              onChange={(e) => setAspectSpec(e.target.value)}
              placeholder="e.g. Link\Aspect"
            />
          </label>
          <label className="checkbox-label">
            <input
              type="checkbox"
              checked={allowMutations}
              onChange={(e) => setAllowMutations(e.target.checked)}
            />
            Allow DB mutations (<code>_NITM</code>, <code>_LINK</code>, <code>_EDIT</code>)
          </label>
        </div>

        <textarea
          aria-label="Abris 1 macro template"
          className="code-textarea macro-editor"
          rows={11}
          value={template}
          onChange={(e) => setTemplate(e.target.value)}
          onKeyDown={(e) => {
            if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
              e.preventDefault();
              void runEval();
            }
          }}
          placeholder="<#FORCLASSES><#NAME><#BREAK>, <#/>"
        />

        <div className="macro-actions-row">
          <button
            type="button"
            disabled={isRunning || !template.trim()}
            onClick={() => void runEval()}
          >
            {isRunning ? 'Evaluating...' : 'Run Macro (Ctrl+Enter)'}
          </button>

          <form className="macro-save-form" onSubmit={handleSaveMacro}>
            <input
              type="text"
              aria-label="Macro name for DB library"
              value={saveName}
              onChange={(e) => setSaveName(e.target.value)}
              placeholder="Macro name (e.g. Cat_Speak)"
            />
            <button
              type="submit"
              className="btn-secondary"
              disabled={isSaving || !saveName.trim() || !template.trim()}
            >
              {isSaving ? 'Saving...' : 'Save to MACRO\\MACRO'}
            </button>
          </form>
        </div>

        {statusMsg && <div className="success-box">{statusMsg}</div>}
        {error && (
          <div className="error-box" role="alert">
            <strong>{error.code}:</strong> {error.message}
          </div>
        )}

        {evalResult && (
          <div className="macro-output-section">
            <div className="macro-output-header">
              <div className="pill-actions">
                <button
                  type="button"
                  className={previewMode === 'raw' ? '' : 'btn-secondary'}
                  onClick={() => setPreviewMode('raw')}
                >
                  Raw Text
                </button>
                <button
                  type="button"
                  className={previewMode === 'html' ? '' : 'btn-secondary'}
                  onClick={() => setPreviewMode('html')}
                >
                  HTML Preview (Sandboxed)
                </button>
              </div>
              <div className="macro-telemetry">
                <span className="tag">steps: {evalResult.steps}</span>
                {evalResult.resolved_method && (
                  <span className="tag">method: {evalResult.resolved_method}</span>
                )}
                {evalResult.mutated && <span className="tag">mutated</span>}
                {evalResult.warnings.length > 0 && (
                  <span className="tag">warnings: {evalResult.warnings.length}</span>
                )}
              </div>
            </div>

            {evalResult.warnings.length > 0 && (
              <div className="macro-warnings">
                {evalResult.warnings.map((w, idx) => (
                  <div key={idx} className="hint-inline">
                    ⚠ {w}
                  </div>
                ))}
              </div>
            )}

            {previewMode === 'raw' ? (
              <pre className="macro-output-pre" data-testid="macro-raw-output">
                {evalResult.output || '(empty output)'}
              </pre>
            ) : (
              <iframe
                title="Sandboxed Abris HTML Preview"
                sandbox=""
                className="macro-html-frame"
                srcDoc={`<!doctype html><html><head><meta charset="utf-8"><style>body{font-family:system-ui,-apple-system,sans-serif;font-size:13.5px;color:#0f172a;margin:12px}table{border-collapse:collapse}th,td{border:1px solid #cbd5e1;padding:6px 8px;text-align:left}th{background:#f8fafc}</style></head><body>${evalResult.output}</body></html>`}
              />
            )}
          </div>
        )}
      </div>

      <aside className="macro-studio-sidebar card" aria-label="DB macro library">
        <h3>DB Library (MACRO\MACRO)</h3>
        <p className="hint-inline">
          Stored as native <code>MACRO</code> objects in your <code>.AB</code> workspace. Supports
          OOP naming: <code>Class_Obj_Method</code> → <code>Class_Method</code> →{' '}
          <code>Parent_Method</code> → <code>Method</code>.
        </p>

        {macros.length === 0 ? (
          <div className="empty-state">No macros saved in this workspace yet.</div>
        ) : (
          <ul className="macro-lib-list">
            {macros.map((m) => (
              <li key={m.name} className="macro-lib-item">
                <div className="macro-lib-meta">
                  <strong>{m.name}</strong>
                  <span className="hint-inline">
                    #{m.object_id} · {m.length} B
                  </span>
                </div>
                <div className="pill-actions">
                  <button
                    type="button"
                    className="btn-ghost"
                    onClick={() => {
                      setTemplate(m.body);
                      setSaveName(m.name);
                    }}
                  >
                    Load
                  </button>
                  <button
                    type="button"
                    className="btn-ghost"
                    onClick={() => void runEval({ macroName: m.name })}
                  >
                    Run OOP
                  </button>
                  <button
                    type="button"
                    className="btn-ghost"
                    onClick={() => void handleDeleteMacro(m.name)}
                  >
                    Delete
                  </button>
                </div>
              </li>
            ))}
          </ul>
        )}
      </aside>
    </div>
  );
};

export default MacroStudio;
