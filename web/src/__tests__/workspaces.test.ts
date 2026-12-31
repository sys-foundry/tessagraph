import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  addWorkspaceNode,
  allNodeDocs,
  doctreePaths,
  findNode,
  loadDoctree,
  moveDocToNode,
  removeWorkspaceNode,
  store,
} from "../store";

/** v0.1.9 — recursive Workspaces tree: sub-workspace addition, document
 * move, node removal without losing a document, loading of the old
 * single-level tree (the server normalizes the legacy `folders` format
 * to `nodes` — conversion covered by the Rust doctree_tests). */

function installTreeMock() {
  let tree: unknown = { nodes: [] };
  let putCount = 0;
  vi.stubGlobal("fetch", (url: string, init: RequestInit = {} as RequestInit) => {
    const u = String(url);
    if (u.endsWith("/api/doctree") && (init?.method ?? "GET") === "PUT") {
      tree = JSON.parse(String(init.body));
      putCount++;
      return Promise.resolve(new Response(JSON.stringify({ ok: true }), { status: 200 }));
    }
    if (u.endsWith("/api/doctree")) {
      return Promise.resolve(new Response(JSON.stringify(tree), { status: 200 }));
    }
    return Promise.resolve(new Response(JSON.stringify({ ok: true }), { status: 200 }));
  });
  return { getPuts: () => putCount };
}

beforeEach(() => {
  store.doctree = { nodes: [] };
  store.boot = { docs: [{ id: "SRS", title: "SRS" }, { id: "STP", title: "STP" }] } as never;
  store.status = "";
  vi.unstubAllGlobals();
});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("nested workspaces", () => {
  it("creates a root workspace then a nested sub-workspace (persisted)", async () => {
    const mock = installTreeMock();
    await addWorkspaceNode("", "System");
    expect(store.doctree.nodes[0]!.name).toBe("System");
    expect(store.doctree.nodes[0]!.id).not.toBe("");
    const sysId = store.doctree.nodes[0]!.id;
    await addWorkspaceNode(sysId, "Tests");
    expect(store.doctree.nodes[0]!.children).toHaveLength(1);
    expect(store.doctree.nodes[0]!.children[0]!.name).toBe("Tests");
    expect(mock.getPuts()).toBe(2);
  });

  it("doctreePaths lists all paths (`System`, `System / Tests`)", async () => {
    installTreeMock();
    await addWorkspaceNode("", "System");
    const sysId = store.doctree.nodes[0]!.id;
    await addWorkspaceNode(sysId, "Tests");
    expect(doctreePaths.value.map((p) => p.label)).toEqual(["System", "System / Tests"]);
  });

  it("moves a document to a deep node and removes it from the others", async () => {
    installTreeMock();
    await addWorkspaceNode("", "System");
    const sysId = store.doctree.nodes[0]!.id;
    await addWorkspaceNode(sysId, "Tests");
    const testsId = store.doctree.nodes[0]!.children[0]!.id;
    // saveDoctree reloads the tree (items replaced) -> go back through findNode
    await moveDocToNode("SRS", testsId);
    const sys = store.doctree.nodes.find((n) => n.id === sysId)!;
    const tests = findNode(testsId)!;
    expect(tests.docs).toEqual(["SRS"]);
    expect(sys.docs).toEqual([]);
  });

  it("removes an inner node: sub-workspace promoted to the parent, document kept", async () => {
    installTreeMock();
    await addWorkspaceNode("", "System");
    const sysId = store.doctree.nodes[0]!.id;
    await addWorkspaceNode(sysId, "Tests");
    const testsId = store.doctree.nodes[0]!.children[0]!.id;
    await moveDocToNode("SRS", testsId);
    await removeWorkspaceNode(sysId);
    // sub-workspace promoted to the root, its document with it (nothing is lost)
    expect(store.doctree.nodes.map((n) => n.name)).toEqual(["Tests"]);
    expect(findNode(testsId)!.docs).toEqual(["SRS"]);
    expect(store.status).toContain("lost");
  });

  it("removes a root node carrying docs: the document leaves the tree (Unclassified), never deleted from the project", async () => {
    installTreeMock();
    await addWorkspaceNode("", "System");
    const sysId = store.doctree.nodes[0]!.id;
    await moveDocToNode("STP", sysId);
    await removeWorkspaceNode(sysId);
    expect(store.doctree.nodes).toEqual([]);
    expect(allNodeDocs().has("STP")).toBe(false);
    expect(store.boot!.docs.some((d) => d.id === "STP")).toBe(true);
  });

  it("loads an old single-level tree (served normalized as `nodes` by the server)", async () => {
    vi.stubGlobal("fetch", () =>
      Promise.resolve(
        new Response(
          JSON.stringify({ nodes: [{ id: "ws-1", name: "legacy", docs: ["RMF"], children: [] }] }),
          { status: 200 },
        ),
      ),
    );
    await loadDoctree();
    expect(store.doctree.nodes).toHaveLength(1);
    const n = store.doctree.nodes[0]!;
    expect(n.name).toBe("legacy");
    expect(n.docs).toEqual(["RMF"]);
    expect(n.children).toEqual([]);
    expect(doctreePaths.value.map((p) => p.label)).toEqual(["legacy"]);
  });
});
