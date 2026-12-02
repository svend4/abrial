import { useCallback, useMemo, useState, type FormEvent } from "react";
import {
  NavLink,
  Navigate,
  Route,
  Routes,
  useNavigate,
} from "react-router-dom";
import { createApi, errorMessage, type Api, type KnowledgeBase } from "./api";
import FactList from "./components/FactList";
import KnowledgeGraph from "./components/KnowledgeGraph";
import SemanticSearch from "./components/SemanticSearch";
import { Pager, RequestStatus, useRequest } from "./components/Request";

function Access({
  authenticated,
  change,
}: {
  authenticated: boolean;
  change: (key: string) => void;
}) {
  const [input, setInput] = useState("");
  return (
    <form
      className="access"
      onSubmit={(event) => {
        event.preventDefault();
        if (input.trim()) {
          change(input.trim());
          setInput("");
        }
      }}
    >
      <label>
        API key{" "}
        <input
          type="password"
          autoComplete="off"
          value={input}
          onChange={(event) => setInput(event.target.value)}
        />
      </label>
      <button type="submit" disabled={!input.trim()}>
        Use key
      </button>
      {authenticated && (
        <button
          type="button"
          onClick={() => {
            change("");
            setInput("");
          }}
        >
          Sign out
        </button>
      )}
    </form>
  );
}

function BaseForm({
  api,
  created,
  cancel,
}: {
  api: Api;
  created: (kb: KnowledgeBase) => void;
  cancel: () => void;
}) {
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [isPublic, setIsPublic] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  async function submit(event: FormEvent) {
    event.preventDefault();
    if (!name.trim()) {
      setError("Enter a name for the knowledge base.");
      return;
    }
    setBusy(true);
    setError("");
    try {
      created(await api.createBase(name.trim(), description, isPublic));
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  }
  return (
    <form className="card fields" onSubmit={submit}>
      <h2>New knowledge base</h2>
      <label>
        Name{" "}
        <input
          value={name}
          onChange={(e) => setName(e.target.value)}
          required
        />
      </label>
      <label>
        Description{" "}
        <textarea
          value={description}
          onChange={(e) => setDescription(e.target.value)}
        />
      </label>
      <label className="checkbox">
        <input
          type="checkbox"
          checked={isPublic}
          onChange={(e) => setIsPublic(e.target.checked)}
        />{" "}
        Publicly readable
      </label>
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
      <div className="actions">
        <button type="submit" disabled={busy}>
          {busy ? "Saving…" : "Save knowledge base"}
        </button>
        <button type="button" disabled={busy} onClick={cancel}>
          Cancel
        </button>
      </div>
    </form>
  );
}

function Workspace({
  api,
  authenticated,
}: {
  api: Api;
  authenticated: boolean;
}) {
  const [page, setPage] = useState(0);
  const [chosen, setChosen] = useState<KnowledgeBase | null>(null);
  const [creating, setCreating] = useState(false);
  const navigate = useNavigate();
  const load = useCallback(
    (signal: AbortSignal) => api.bases(page, signal),
    [api, page],
  );
  const request = useRequest(load);
  const bases = request.data?.knowledge_bases ?? [];
  const selected = chosen
    ? (bases.find((kb) => kb.id === chosen.id) ?? chosen)
    : bases[0];
  const options =
    selected && !bases.some((kb) => kb.id === selected.id)
      ? [selected, ...bases]
      : bases;
  function created(kb: KnowledgeBase) {
    setPage(0);
    setChosen(kb);
    setCreating(false);
    request.retry();
    navigate("/facts");
  }
  return (
    <>
      <section className="base-selector" aria-label="Knowledge bases">
        <div className="heading">
          <h2>Knowledge bases</h2>
          {authenticated && !creating && (
            <button type="button" onClick={() => setCreating(true)}>
              Create knowledge base
            </button>
          )}
        </div>
        {creating && (
          <BaseForm
            api={api}
            created={created}
            cancel={() => setCreating(false)}
          />
        )}
        {!request.data ? (
          <RequestStatus {...request} />
        ) : (
          <>
            {options.length ? (
              <label>
                Selected knowledge base
                <select
                  value={selected?.id ?? ""}
                  onChange={(e) =>
                    setChosen(
                      options.find((kb) => kb.id === e.target.value) ?? null,
                    )
                  }
                >
                  {options.map((kb) => (
                    <option key={kb.id} value={kb.id}>
                      {kb.name}
                    </option>
                  ))}
                </select>
              </label>
            ) : (
              <p>
                {authenticated
                  ? "No knowledge bases available. Create your first base."
                  : "No public knowledge bases available. Use an API key to access private bases."}
              </p>
            )}
            <Pager
              page={page}
              count={request.data.count}
              onPage={(next) => {
                setPage(next);
                setChosen(null);
              }}
              label="Knowledge base pages"
            />
          </>
        )}
      </section>
      {request.data && selected && (
        <section key={selected.id} className="workspace">
          <nav className="tabs" aria-label="Knowledge base views">
            <NavLink to="/facts">Facts</NavLink>
            <NavLink to="/search">Search</NavLink>
            <NavLink to="/graph">Graph</NavLink>
          </nav>
          <Routes>
            <Route
              path="/facts"
              element={<FactList api={api} base={selected} />}
            />
            <Route
              path="/search"
              element={<SemanticSearch api={api} base={selected} />}
            />
            <Route
              path="/graph"
              element={<KnowledgeGraph api={api} base={selected} />}
            />
            <Route path="*" element={<Navigate to="/facts" replace />} />
          </Routes>
        </section>
      )}
    </>
  );
}

export default function App() {
  const [session, setSession] = useState({ token: "", version: 0 });
  const api = useMemo(() => createApi(session.token), [session.token]);
  const health = useRequest(api.health);
  return (
    <main className="app">
      <header>
        <div>
          <h1>Abrial</h1>
          <p>Knowledge base workspace</p>
        </div>
        <div className="health" role="status">
          API:{" "}
          {health.error ? "Unavailable" : (health.data?.status ?? "Checking…")}
          {health.error && (
            <button type="button" onClick={health.retry}>
              Retry status
            </button>
          )}
        </div>
      </header>
      <Access
        authenticated={!!session.token}
        change={(token) =>
          setSession((previous) => ({ token, version: previous.version + 1 }))
        }
      />
      <Workspace
        key={session.version}
        api={api}
        authenticated={!!session.token}
      />
    </main>
  );
}
