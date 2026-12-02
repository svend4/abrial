import { useState } from "react";
import type { Api, KnowledgeBase } from "../api";
import FactList from "./FactList";

export default function SemanticSearch({
  api,
  base,
}: {
  api: Api;
  base: KnowledgeBase;
}) {
  const [input, setInput] = useState("");
  const [query, setQuery] = useState("");
  return (
    <section>
      <h2>Search facts</h2>
      <form
        className="card fields"
        onSubmit={(event) => {
          event.preventDefault();
          setQuery(input.trim());
        }}
      >
        <label>
          Text in entity, property, value or source
          <input
            type="search"
            value={input}
            onChange={(event) => setInput(event.target.value)}
          />
        </label>
        <button type="submit">Search</button>
      </form>
      {query && (
        <FactList key={query} api={api} base={base} query={query} search />
      )}
    </section>
  );
}
