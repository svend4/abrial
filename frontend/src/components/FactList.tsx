import { useCallback, useState } from "react";
import {
  displayValue,
  errorMessage,
  type Api,
  type Fact,
  type KnowledgeBase,
} from "../api";
import FactForm from "./FactForm";
import History from "./History";
import { Pager, RequestStatus, useRequest } from "./Request";

export default function FactList({
  api,
  base,
  query = "",
  search = false,
}: {
  api: Api;
  base: KnowledgeBase;
  query?: string;
  search?: boolean;
}) {
  const [page, setPage] = useState(0);
  const [form, setForm] = useState<Fact | "new" | null>(null);
  const [history, setHistory] = useState<Fact | null>(null);
  const [deleting, setDeleting] = useState<Fact | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const load = useCallback(
    (signal: AbortSignal) => api.facts(base.id, page, query, signal),
    [api, base.id, page, query],
  );
  const request = useRequest(load);

  function changePage(next: number) {
    setPage(next);
    setForm(null);
    setHistory(null);
    setDeleting(null);
    setError("");
  }

  function saved() {
    if (form === "new") setPage(0);
    setForm(null);
    setHistory(null);
    request.retry();
  }

  async function remove() {
    if (!deleting) return;
    setBusy(true);
    setError("");
    try {
      await api.deleteFact(deleting.id);
      if (request.data?.facts.length === 1 && page > 0) setPage(page - 1);
      setDeleting(null);
      setHistory(null);
      request.retry();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <section aria-label={search ? "Search results" : "Facts"}>
      <div className="heading">
        <h2>{search ? "Search results" : "Facts"}</h2>
        {!search && base.can_write && !form && (
          <button type="button" onClick={() => setForm("new")}>
            Add fact
          </button>
        )}
      </div>
      {form && (
        <FactForm
          key={form === "new" ? "new" : form.id}
          api={api}
          kb={base.id}
          fact={form === "new" ? undefined : form}
          onSaved={saved}
          onCancel={() => setForm(null)}
        />
      )}
      {!request.data ? (
        <RequestStatus {...request} />
      ) : (
        <>
          <p className="count" role="status">
            {request.data.count} {request.data.count === 1 ? "fact" : "facts"}
            {search ? " found" : " in this base"}
          </p>
          {!request.data.count && (
            <p>
              {search
                ? "No facts match this query."
                : "This knowledge base has no facts."}
            </p>
          )}
          {request.data.facts.length > 0 && (
            <div className="table-scroll">
              <table>
                <caption className="sr-only">Facts in {base.name}</caption>
                <thead>
                  <tr>
                    <th>Entity</th>
                    <th>Property</th>
                    <th>Value</th>
                    <th>Confidence</th>
                    <th>Actions</th>
                  </tr>
                </thead>
                <tbody>
                  {request.data.facts.map((fact) => (
                    <tr key={fact.id}>
                      <td>{fact.entity_id}</td>
                      <td>{fact.property}</td>
                      <td>
                        <code>{displayValue(fact.value)}</code>
                      </td>
                      <td>{Math.round(fact.confidence * 100)}%</td>
                      <td>
                        <div className="actions">
                          <button
                            type="button"
                            onClick={() => setHistory(fact)}
                          >
                            History
                          </button>
                          {base.can_write && !search && (
                            <>
                              <button
                                type="button"
                                onClick={() => {
                                  setForm(fact);
                                  setDeleting(null);
                                }}
                              >
                                Edit
                              </button>
                              <button
                                type="button"
                                onClick={() => {
                                  setDeleting(fact);
                                  setForm(null);
                                  setError("");
                                }}
                              >
                                Delete
                              </button>
                            </>
                          )}
                        </div>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
          <Pager
            page={page}
            count={request.data.count}
            onPage={changePage}
            label="Fact pages"
          />
        </>
      )}
      {deleting && (
        <section aria-label="Confirm deletion" className="card">
          <p>
            Delete the fact {deleting.entity_id} · {deleting.property}?
          </p>
          <div className="actions">
            <button type="button" disabled={busy} onClick={remove}>
              Confirm deletion
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={() => setDeleting(null)}
            >
              Cancel deletion
            </button>
          </div>
          {error && (
            <p role="alert" className="error">
              {error}
            </p>
          )}
        </section>
      )}
      {history && (
        <History
          key={history.id}
          api={api}
          fact={history}
          close={() => setHistory(null)}
        />
      )}
    </section>
  );
}
