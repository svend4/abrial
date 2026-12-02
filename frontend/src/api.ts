export interface KnowledgeBase {
  id: string;
  name: string;
  description: string | null;
  is_public: boolean;
  can_write: boolean;
}

export interface Fact {
  id: string;
  kb_id: string;
  entity_id: string;
  property: string;
  value: unknown;
  confidence: number;
  provenance: string | null;
  created_at: string;
  updated_at: string;
}

export type FactFields = Pick<
  Fact,
  "entity_id" | "property" | "value" | "confidence" | "provenance"
>;

export interface HistoryEntry {
  action: string;
  performed_by: string | null;
  source: string | null;
  confidence: number | null;
  created_at: string;
}

export const PAGE_SIZE = 20;

function paging(page: number) {
  return new URLSearchParams({
    limit: String(PAGE_SIZE),
    offset: String(page * PAGE_SIZE),
  });
}

export function createApi(token: string) {
  async function request<T>(
    path: string,
    method: string,
    signal?: AbortSignal,
    body?: unknown,
  ): Promise<T> {
    const headers: Record<string, string> = { Accept: "application/json" };
    if (token) headers.Authorization = "Bearer " + token;
    if (body !== undefined) headers["Content-Type"] = "application/json";
    const response = await fetch("/api/v1" + path, {
      method,
      signal,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    if (!response.ok) {
      const problem = await response.json().catch(() => null);
      throw new Error(
        typeof problem?.error === "string"
          ? problem.error
          : "Request failed (HTTP " + response.status + ").",
      );
    }
    return response.status === 204 ? (undefined as T) : response.json();
  }

  return {
    health: (signal: AbortSignal) =>
      request<{ status: string }>("/health", "GET", signal),
    bases: (page: number, signal: AbortSignal) =>
      request<{ knowledge_bases: KnowledgeBase[]; count: number }>(
        "/kb?" + paging(page),
        "GET",
        signal,
      ),
    createBase: (name: string, description: string, isPublic: boolean) =>
      request<KnowledgeBase>("/kb", "POST", undefined, {
        name,
        description: description.trim() || null,
        is_public: isPublic,
      }),
    facts: (kb: string, page: number, query: string, signal: AbortSignal) => {
      const params = paging(page);
      params.set("kb_id", kb);
      if (query) params.set("q", query);
      return request<{ facts: Fact[]; count: number }>(
        "/facts?" + params,
        "GET",
        signal,
      );
    },
    createFact: (kb: string, fields: FactFields) =>
      request<Fact>("/facts", "POST", undefined, { ...fields, kb_id: kb }),
    updateFact: (id: string, { value, confidence, provenance }: FactFields) =>
      request<Fact>("/facts/" + encodeURIComponent(id), "PUT", undefined, {
        value,
        confidence,
        provenance,
      }),
    deleteFact: (id: string) =>
      request<void>("/facts/" + encodeURIComponent(id), "DELETE"),
    history: (id: string, page: number, signal: AbortSignal) =>
      request<{ entries: HistoryEntry[]; count: number }>(
        "/facts/" + encodeURIComponent(id) + "/provenance?" + paging(page),
        "GET",
        signal,
      ),
  };
}

export type Api = ReturnType<typeof createApi>;

export function errorMessage(error: unknown) {
  return error instanceof Error
    ? error.message
    : "The request could not be completed.";
}

export function displayValue(value: unknown): string {
  return typeof value === "string" ? value : JSON.stringify(value);
}
