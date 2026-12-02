import { afterEach, describe, expect, it, vi } from "vitest";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import {
  createApi,
  PAGE_SIZE,
  type Fact,
  type KnowledgeBase,
} from "../src/api";
import App from "../src/App";
import FactList from "../src/components/FactList";
import KnowledgeGraph from "../src/components/KnowledgeGraph";
import SemanticSearch from "../src/components/SemanticSearch";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});
const kb: KnowledgeBase = {
  id: "one",
  name: "One",
  description: null,
  can_write: true,
  is_public: false,
};
function fixture(id = "1"): Fact {
  return {
    id,
    kb_id: kb.id,
    entity_id: "Tower " + id,
    property: "city",
    value: "Paris",
    created_at: "2026-01-01T10:00:00Z",
    updated_at: "2026-01-01T10:00:00Z",
    provenance: "Register",
    confidence: 0.9,
  };
}
function json(value: unknown, status = 200) {
  return Response.json(value, { status });
}

describe("knowledge base workspace", () => {
  it("scopes searches and pagination to a base, and uses the same-origin API", async () => {
    const fetch = vi.fn().mockResolvedValue(json({ facts: [], count: 0 }));
    vi.stubGlobal("fetch", fetch);
    await createApi("writer").facts(
      "one",
      5,
      "a & b",
      new AbortController().signal,
    );
    const [url, init] = fetch.mock.calls[0];
    const parsed = new URL(url, "http://fixture");
    expect(parsed.pathname).toBe("/api/v1/facts");
    expect(Object.fromEntries(parsed.searchParams)).toEqual({
      kb_id: "one",
      q: "a & b",
      limit: String(PAGE_SIZE),
      offset: "100",
    });
    expect(init.headers.Authorization).toBe("Bearer writer");
  });

  it("exposes the 101st fact and reports the server total", async () => {
    const api = createApi("");
    const list = vi
      .spyOn(api, "facts")
      .mockImplementation(async (_kb, page) => ({
        facts: [fixture(String(page * PAGE_SIZE + 1))],
        count: 101,
      }));
    render(<FactList api={api} base={kb} />);
    expect(await screen.findByText("101 facts in this base")).toBeTruthy();
    for (let page = 1; page <= 5; page++) {
      fireEvent.click(screen.getByRole("button", { name: "Next" }));
      await screen.findByText("Tower " + (page * PAGE_SIZE + 1));
    }
    expect(list.mock.calls.at(-1)?.slice(0, 3)).toEqual(["one", 5, ""]);
    expect(
      (screen.getByRole("button", { name: "Next" }) as HTMLButtonElement)
        .disabled,
    ).toBe(true);
  });

  it("uses the submitted query and selected base, including empty results", async () => {
    const api = createApi("");
    const list = vi
      .spyOn(api, "facts")
      .mockImplementation(async (id, _page, q) =>
        q === "Paris" && id === "one"
          ? { facts: [fixture()], count: 1 }
          : { facts: [], count: 0 },
      );
    const view = render(<SemanticSearch api={api} base={kb} />);
    const input = screen.getByRole("searchbox");
    fireEvent.change(input, { target: { value: "Paris" } });
    expect(list).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Search" }));
    expect(await screen.findByText("Tower 1")).toBeTruthy();
    view.rerender(<SemanticSearch api={api} base={{ ...kb, id: "two" }} />);
    expect(await screen.findByText("No facts match this query.")).toBeTruthy();
    expect(screen.queryByText("Tower 1")).toBeNull();
    expect(list.mock.calls.at(-1)?.slice(0, 3)).toEqual(["two", 0, "Paris"]);
  });

  it("uses stored sources for graph connections and shows a blank graph for an empty base", async () => {
    const api = createApi("");
    vi.spyOn(api, "facts").mockImplementation(async (id) =>
      id === kb.id ? { facts: [fixture()], count: 1 } : { facts: [], count: 0 },
    );
    vi.spyOn(api, "history").mockResolvedValue({
      entries: [
        {
          action: "create",
          performed_by: "writer",
          created_at: "2026-01-01T10:00:00Z",
          source: "Original source",
          confidence: 0.9,
        },
      ],
      count: 1,
    });
    const view = render(<KnowledgeGraph api={api} base={kb} />);
    fireEvent.click(
      await screen.findByRole("button", { name: "Tower 1 → city → Paris" }),
    );
    expect(
      await within(
        screen.getByRole("region", { name: "Fact history" }),
      ).findByText("Source: Original source"),
    ).toBeTruthy();
    view.rerender(<KnowledgeGraph api={api} base={{ ...kb, id: "empty" }} />);
    await screen.findByText("This knowledge base has no facts.");
    expect(screen.queryByRole("img")).toBeNull();
  });

  it("drops private content immediately on sign-out, even if an old request resolves late", async () => {
    let finishPrivate: (response: Response) => void = () => {};
    vi.stubGlobal(
      "fetch",
      vi.fn(async (url: string, init: RequestInit) => {
        const secret =
          (init.headers as Record<string, string>).Authorization ===
          "Bearer writer";
        if (url.endsWith("/health")) return json({ status: "healthy" });
        if (url.includes("/kb?"))
          return json({
            knowledge_bases: secret ? [kb] : [],
            count: secret ? 1 : 0,
          });
        return new Promise<Response>((resolve) => {
          finishPrivate = resolve;
        });
      }),
    );
    render(
      <MemoryRouter>
        <App />
      </MemoryRouter>,
    );
    await screen.findByText(/No public knowledge bases/);
    fireEvent.change(screen.getByLabelText("API key"), {
      target: { value: "writer" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Use key" }));
    await screen.findByRole("button", { name: "Add fact" });
    fireEvent.click(screen.getByRole("button", { name: "Sign out" }));
    finishPrivate(json({ facts: [fixture()], count: 1 }));
    await waitFor(() =>
      expect(screen.getByText(/No public knowledge bases/)).toBeTruthy(),
    );
    expect(screen.queryByRole("button", { name: "Add fact" })).toBeNull();
    expect(screen.queryByText("Tower 1")).toBeNull();
  });
});
