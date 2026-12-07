import React, { useEffect, useState } from 'react';
import { TxTraceEvent } from '../api/client';

interface RuleDebuggerProps {
  events: TxTraceEvent[];
  rawTrace: string[];
}

function kindLabel(kind: string): string {
  switch (kind) {
    case 'root':
      return 'ROOT FACT';
    case 'root_event':
      return 'ROOT EVENT';
    case 'root_update':
      return 'ROOT UPDATE';
    case 'try_rule':
      return 'TRY RULE';
    case 'assert_fact':
      return 'ASSERT';
    case 'update_fact':
      return 'UPDATE';
    case 'replace_fact':
      return 'REPLACE';
    case 'retract_fact':
      return 'RETRACT';
    case 'event':
      return 'EVENT';
    case 'backtrack':
      return 'BACKTRACK';
    case 'commit':
      return 'COMMIT';
    case 'rollback':
      return 'ROLLBACK';
    default:
      return kind.toUpperCase();
  }
}

const RuleDebugger: React.FC<RuleDebuggerProps> = ({ events, rawTrace }) => {
  const [stepIdx, setStepIdx] = useState(0);

  useEffect(() => {
    setStepIdx(0);
  }, [events]);

  if (events.length === 0) {
    if (rawTrace.length === 0) {
      return null;
    }
    return (
      <details open>
        <summary>Execution &amp; Backtracking Trace ({rawTrace.length} steps)</summary>
        <ol className="trace-list">
          {rawTrace.map((line, idx) => (
            <li key={idx}>
              <code>{line}</code>
            </li>
          ))}
        </ol>
      </details>
    );
  }

  const clampedIdx = Math.min(stepIdx, events.length - 1);
  const current = events[clampedIdx];
  const bindings = Object.entries(current.bindings);
  const backtrackCount = events.filter((e) => e.kind === 'backtrack').length;

  return (
    <div className="rule-debugger" aria-label="Step-by-step rule debugger">
      <div className="debugger-toolbar">
        <div className="debugger-title">
          <strong>Rule Trace Debugger</strong>
          <span className="pill">
            Step {clampedIdx + 1} / {events.length}
          </span>
          {backtrackCount > 0 && (
            <span className="tag trace-kind-backtrack">
              {backtrackCount} backtrack{backtrackCount === 1 ? '' : 's'}
            </span>
          )}
        </div>
        <div className="debugger-controls">
          <button
            type="button"
            className="btn-ghost"
            disabled={clampedIdx === 0}
            onClick={() => setStepIdx(0)}
          >
            First
          </button>
          <button
            type="button"
            className="btn-ghost"
            disabled={clampedIdx === 0}
            onClick={() => setStepIdx((i) => Math.max(0, i - 1))}
          >
            Prev
          </button>
          <button
            type="button"
            className="btn-ghost"
            disabled={clampedIdx >= events.length - 1}
            onClick={() => setStepIdx((i) => Math.min(events.length - 1, i + 1))}
          >
            Next
          </button>
          <button
            type="button"
            className="btn-ghost"
            disabled={clampedIdx >= events.length - 1}
            onClick={() => setStepIdx(events.length - 1)}
          >
            Last
          </button>
        </div>
      </div>

      {events.length > 1 && (
        <input
          type="range"
          aria-label="Rule execution step slider"
          className="debugger-slider"
          min={0}
          max={events.length - 1}
          value={clampedIdx}
          onChange={(e) => setStepIdx(Number(e.target.value))}
        />
      )}

      <div className="debugger-body">
        <ol className="debugger-timeline">
          {events.map((ev, idx) => (
            <li
              key={`${ev.step}-${idx}`}
              className={
                idx === clampedIdx
                  ? `timeline-item active timeline-${ev.kind}`
                  : `timeline-item timeline-${ev.kind}`
              }
              style={{ paddingLeft: `${8 + Math.min(ev.depth, 8) * 14}px` }}
            >
              <button
                type="button"
                className="timeline-btn"
                onClick={() => setStepIdx(idx)}
                aria-current={idx === clampedIdx ? 'step' : undefined}
              >
                <span className="timeline-step">#{ev.step}</span>
                <span className={`tag trace-kind-${ev.kind}`}>{kindLabel(ev.kind)}</span>
                <span className="timeline-detail">{ev.detail}</span>
              </button>
            </li>
          ))}
        </ol>

        <div className="debugger-inspector" aria-label="Selected step details">
          <div className="inspector-head">
            <span className={`tag trace-kind-${current.kind}`}>{kindLabel(current.kind)}</span>
            <span className="muted">
              Step #{current.step} · Depth {current.depth}
            </span>
          </div>
          {current.rule_name && (
            <div className="inspector-meta">
              Rule: <code>{current.rule_name}</code>
              {current.alt_index !== null && current.alt_total !== null && (
                <span>
                  {' '}
                  · Branch #{current.alt_index}/{current.alt_total}
                </span>
              )}
            </div>
          )}
          <p className="inspector-detail">
            <code>{current.detail}</code>
          </p>
          {bindings.length > 0 && (
            <div className="inspector-bindings">
              <strong>Variable Bindings</strong>
              <table className="data-table compact-table">
                <thead>
                  <tr>
                    <th>Variable</th>
                    <th>Value</th>
                  </tr>
                </thead>
                <tbody>
                  {bindings.map(([k, v]) => (
                    <tr key={k}>
                      <td>
                        <code>{k}</code>
                      </td>
                      <td>
                        <code>{v}</code>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>
      </div>

      {rawTrace.length > 0 && (
        <details className="raw-trace-details">
          <summary>Raw text trace ({rawTrace.length} lines)</summary>
          <ol className="trace-list">
            {rawTrace.map((line, idx) => (
              <li key={idx}>
                <code>{line}</code>
              </li>
            ))}
          </ol>
        </details>
      )}
    </div>
  );
};

export default RuleDebugger;
