import { useCallback, useState } from "react";
import type { Api, Fact } from "../api";
import { Pager, RequestStatus, useRequest } from "./Request";

export default function History({
  api,
  fact,
  close,
}: {
  api: Api;
  fact: Fact;
  close: () => void;
}) {
  const [page, setPage] = useState(0);
  const load = useCallback(
    (signal: AbortSignal) => api.history(fact.id, page, signal),
    [api, fact.id, page],
  );
  const request = useRequest(load);
  return (
    <section className="card" aria-label="Fact history">
      <div className="heading">
        <h3>
          History of {fact.entity_id} · {fact.property}
        </h3>
        <button type="button" onClick={close}>
          Close history
        </button>
      </div>
      <p>Current source: {fact.provenance ?? "No source recorded"}</p>
      {!request.data ? (
        <RequestStatus {...request} />
      ) : (
        <>
          {!request.data.count && <p>No recorded changes.</p>}
          <ol className="history">
            {request.data.entries.map((entry, index) => (
              <li key={index}>
                <strong>{entry.action}</strong> ·{" "}
                {new Date(entry.created_at).toLocaleString()}
                <div>
                  Actor: {entry.performed_by ?? "Unknown"} · Confidence:{" "}
                  {entry.confidence == null
                    ? "Unknown"
                    : String(entry.confidence)}
                </div>
                <div>Source: {entry.source ?? "No source recorded"}</div>
              </li>
            ))}
          </ol>
          <Pager
            page={page}
            count={request.data.count}
            onPage={setPage}
            label="History pages"
          />
        </>
      )}
    </section>
  );
}
