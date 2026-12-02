import { useCallback, useState } from "react";
import { displayValue, type Api, type KnowledgeBase } from "../api";
import { Pager, RequestStatus, useRequest } from "./Request";
import History from "./History";

function short(text: string) {
  return text.length > 23 ? text.slice(0, 22) + "…" : text;
}

export default function KnowledgeGraph({
  api,
  base,
}: {
  api: Api;
  base: KnowledgeBase;
}) {
  const [page, setPage] = useState(0);
  const [selectedId, setSelectedId] = useState("");
  const load = useCallback(
    (signal: AbortSignal) => api.facts(base.id, page, "", signal),
    [api, base.id, page],
  );
  const request = useRequest(load);
  const active = request.data?.facts.find((fact) => fact.id === selectedId);
  return (
    <section>
      <h2>Fact graph</h2>
      {!request.data ? (
        <RequestStatus {...request} />
      ) : (
        <>
          {request.data.count === 0 ? (
            <p>This knowledge base has no facts.</p>
          ) : (
            <>
              <p>
                Each connection runs from an entity to its value. Its label is
                the recorded property.
              </p>
              <svg
                className="graph"
                role="img"
                aria-label={
                  "Graph of " +
                  request.data.facts.length +
                  " facts on this page. Full descriptions follow."
                }
                viewBox={"0 0 640 " + (request.data.facts.length * 52 + 6)}
              >
                <defs>
                  <marker
                    id="arrow"
                    markerWidth="7"
                    markerHeight="7"
                    refX="6"
                    refY="3"
                    orient="auto"
                  >
                    <path
                      d="M0,0 L6,3 L0,6"
                      fill="none"
                      stroke="currentColor"
                    />
                  </marker>
                </defs>
                {request.data.facts.map((fact, index) => {
                  const y = index * 52 + 26;
                  return (
                    <g
                      key={fact.id}
                      className={fact.id === selectedId ? "selected" : ""}
                    >
                      <rect x="2" y={y - 14} width="190" height="28" rx="6" />
                      <text x="97" y={y + 4}>
                        {short(fact.entity_id)}
                      </text>
                      <line
                        x1="194"
                        y1={y + 5}
                        x2="443"
                        y2={y + 5}
                        markerEnd="url(#arrow)"
                      />
                      <text x="320" y={y}>
                        {short(fact.property)}
                      </text>
                      <rect x="448" y={y - 14} width="190" height="28" rx="6" />
                      <text x="543" y={y + 4}>
                        {short(displayValue(fact.value))}
                      </text>
                    </g>
                  );
                })}
              </svg>
              <ul className="connections">
                {request.data.facts.map((fact) => (
                  <li key={fact.id}>
                    <button
                      type="button"
                      aria-pressed={selectedId === fact.id}
                      onClick={() => setSelectedId(fact.id)}
                    >
                      {fact.entity_id} → {fact.property} →{" "}
                      {displayValue(fact.value)}
                    </button>
                  </li>
                ))}
              </ul>
            </>
          )}
          <Pager
            page={page}
            count={request.data.count}
            onPage={(next) => {
              setPage(next);
              setSelectedId("");
            }}
            label="Graph pages"
          />
          {active && (
            <History
              key={active.id}
              api={api}
              fact={active}
              close={() => setSelectedId("")}
            />
          )}
        </>
      )}
    </section>
  );
}
