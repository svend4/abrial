import { useState, type FormEvent } from "react";
import { errorMessage, type Api, type Fact } from "../api";

interface Props {
  api: Api;
  kb: string;
  fact?: Fact;
  onSaved: () => void;
  onCancel: () => void;
}

export default function FactForm({ api, kb, fact, onSaved, onCancel }: Props) {
  const [entity, setEntity] = useState(fact?.entity_id ?? "");
  const [property, setProperty] = useState(fact?.property ?? "");
  const [value, setValue] = useState(fact ? JSON.stringify(fact.value) : "");
  const [confidence, setConfidence] = useState(String(fact?.confidence ?? 1));
  const [source, setSource] = useState(fact?.provenance ?? "");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  async function submit(event: FormEvent) {
    event.preventDefault();
    let parsed: unknown;
    try {
      parsed = JSON.parse(value);
    } catch {
      setError(
        "Enter valid JSON for the value. Enclose text in double quotes.",
      );
      return;
    }
    if (!entity.trim() || !property.trim()) {
      setError("Enter an entity and a property.");
      return;
    }
    const fields = {
      entity_id: entity.trim(),
      property: property.trim(),
      value: parsed,
      confidence: Number(confidence),
      provenance: source.trim() || null,
    };
    setBusy(true);
    setError("");
    try {
      if (fact) await api.updateFact(fact.id, fields);
      else await api.createFact(kb, fields);
      onSaved();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <form className="card fields" onSubmit={submit}>
      <h3>{fact ? "Edit fact" : "New fact"}</h3>
      <label>
        Entity{" "}
        <input
          value={entity}
          required
          readOnly={!!fact}
          onChange={(e) => setEntity(e.target.value)}
        />
      </label>
      <label>
        Property{" "}
        <input
          value={property}
          required
          readOnly={!!fact}
          onChange={(e) => setProperty(e.target.value)}
        />
      </label>
      <label>
        Value (JSON){" "}
        <textarea
          value={value}
          required
          placeholder={'"example", 42, true or null'}
          onChange={(e) => setValue(e.target.value)}
        />
      </label>
      <label>
        Confidence (0–1){" "}
        <input
          type="number"
          step="any"
          min="0"
          max="1"
          value={confidence}
          required
          onChange={(e) => setConfidence(e.target.value)}
        />
      </label>
      <label>
        Source{" "}
        <textarea value={source} onChange={(e) => setSource(e.target.value)} />
      </label>
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
      <div className="actions">
        <button disabled={busy} type="submit">
          {busy ? "Saving…" : "Save fact"}
        </button>
        <button disabled={busy} type="button" onClick={onCancel}>
          Cancel
        </button>
      </div>
    </form>
  );
}
