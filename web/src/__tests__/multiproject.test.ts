/** v0.1.11 — multi-projets : URLs scopées + garde-fou PENDING. */
import { describe, it, expect, vi, beforeEach } from "vitest";
import { api, routing } from "../api";
import { store, switchProject, doSwitchProject } from "../store";

const fetchMock = vi.hoisted(() =>
  vi.fn(async (url: string | URL | Request): Promise<Response> => {
    const u = String(url);
    const json = (): unknown => {
      if (u.endsWith("/projects"))
        return { multi_project_mode: true, default_id: "p1", projects: [{ id: "p1", name: "P1", default: true }, { id: "p2", name: "P2" }] };
      if (u.includes("/bootstrap")) return { project: { name: "P", key: "P" }, kinds: [], statuses: [], workflow: {}, docs: [], attr_keys: [], total: 0, kind_counts: {}, by_status: {} };
      if (u.includes("/doc/")) return { id: "SRS", title: "T", sections: [] };
      if (u.includes("/items")) return { items: [] };
      if (u.includes("/uidmap")) return {};
      if (u.includes("/linkrels")) return { rows: [], total: 0 };
      if (u.includes("/doctree")) return { nodes: [] };
      return {};
    };
    return new Response(JSON.stringify(json()), { status: 200, headers: { "Content-Type": "application/json" } });
  }),
);

beforeEach(() => {
  fetchMock.mockClear();
  vi.stubGlobal("fetch", fetchMock);
  try { localStorage.clear(); } catch { /* noop */ }
});

describe("routage API multi-projets", () => {
  it("préfixe les requêtes métier par /api/p/<projectId>", async () => {
    routing.projectId = "p1";
    await api.items();
    expect(fetchMock).toHaveBeenCalledWith("/api/p/p1/items", expect.objectContaining({}));
    await api.bootstrap();
    expect(fetchMock).toHaveBeenCalledWith("/api/p/p1/bootstrap", expect.objectContaining({}));
  });

  it("sans projet sélectionné : /api non scopé", async () => {
    routing.projectId = "";
    await api.bootstrap();
    expect(fetchMock).toHaveBeenCalledWith("/api/bootstrap", expect.objectContaining({}));
  });

  it("api.projects n'est jamais scopée", async () => {
    routing.projectId = "p9";
    await api.projects();
    expect(fetchMock.mock.calls[0]?.[0]).toBe("/api/projects");
  });
});

describe("bascule de projet", () => {
  it("garde-fou : PENDING non vide → modale, pas de bascule", () => {
    store.projectId = "p1";
    routing.projectId = "p1";
    store.pending.push({ id: "X", field: "title", value: "v", baseRevision: 1 });
    switchProject("p2");
    expect(store.projectGuard).not.toBeNull();
    expect(store.projectGuard?.target).toBe("p2");
    expect(store.projectId).toBe("p1");
    store.projectGuard = null;
    store.pending.length = 0;
  });

  it("bascule effective : PENDING réinitialisé, projectId changé", async () => {
    store.projectId = "p1";
    routing.projectId = "p1";
    store.pending.push({ id: "X", field: "title", value: "v", baseRevision: 1 });
    await doSwitchProject("p2");
    expect(store.projectId).toBe("p2");
    expect(routing.projectId).toBe("p2");
    expect(store.pending.length).toBe(0);
    expect(store.projectGuard).toBeNull();
  });
});
