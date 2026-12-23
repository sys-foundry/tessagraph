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

/** v0.1.9 — arbre Workspaces récursif : ajout de sous-espace, déplacement
 * de document, suppression de nœud sans perte de document, chargement de
 * l'ancien arbre à un niveau (le serveur normalise l'ancien format
 * `folders` en `nodes` — conversion couverte par doctree_tests Rust). */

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

describe("workspaces imbriqués", () => {
  it("crée un espace racine puis un sous-espace imbriqué (persistés)", async () => {
    const mock = installTreeMock();
    await addWorkspaceNode("", "Système");
    expect(store.doctree.nodes[0]!.name).toBe("Système");
    expect(store.doctree.nodes[0]!.id).not.toBe("");
    const sysId = store.doctree.nodes[0]!.id;
    await addWorkspaceNode(sysId, "Tests");
    expect(store.doctree.nodes[0]!.children).toHaveLength(1);
    expect(store.doctree.nodes[0]!.children[0]!.name).toBe("Tests");
    expect(mock.getPuts()).toBe(2);
  });

  it("doctreePaths liste tous les chemins (`Système`, `Système / Tests`)", async () => {
    installTreeMock();
    await addWorkspaceNode("", "Système");
    const sysId = store.doctree.nodes[0]!.id;
    await addWorkspaceNode(sysId, "Tests");
    expect(doctreePaths().map((p) => p.label)).toEqual(["Système", "Système / Tests"]);
  });

  it("déplace un document vers un nœud profond et le retire des autres", async () => {
    installTreeMock();
    await addWorkspaceNode("", "Système");
    const sysId = store.doctree.nodes[0]!.id;
    await addWorkspaceNode(sysId, "Tests");
    const testsId = store.doctree.nodes[0]!.children[0]!.id;
    // saveDoctree recharge l'arbre (objets remplacés) → repasser par findNode
    await moveDocToNode("SRS", testsId);
    const sys = store.doctree.nodes.find((n) => n.id === sysId)!;
    const tests = findNode(testsId)!;
    expect(tests.docs).toEqual(["SRS"]);
    expect(sys.docs).toEqual([]);
  });

  it("supprime un nœud interne : sous-espace promu au parent, document conservé", async () => {
    installTreeMock();
    await addWorkspaceNode("", "Système");
    const sysId = store.doctree.nodes[0]!.id;
    await addWorkspaceNode(sysId, "Tests");
    const testsId = store.doctree.nodes[0]!.children[0]!.id;
    await moveDocToNode("SRS", testsId);
    await removeWorkspaceNode(sysId);
    // sous-espace promu à la racine, son document avec lui (rien n'est perdu)
    expect(store.doctree.nodes.map((n) => n.name)).toEqual(["Tests"]);
    expect(findNode(testsId)!.docs).toEqual(["SRS"]);
    expect(store.status).toContain("perdu");
  });

  it("supprime un nœud racine porteur de docs : le document sort de l'arbre (Non classés), jamais supprimé du projet", async () => {
    installTreeMock();
    await addWorkspaceNode("", "Système");
    const sysId = store.doctree.nodes[0]!.id;
    await moveDocToNode("STP", sysId);
    await removeWorkspaceNode(sysId);
    expect(store.doctree.nodes).toEqual([]);
    expect(allNodeDocs().has("STP")).toBe(false);
    expect(store.boot!.docs.some((d) => d.id === "STP")).toBe(true);
  });

  it("charge un ancien arbre à un niveau (servi normalisé en `nodes` par le serveur)", async () => {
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
    expect(doctreePaths().map((p) => p.label)).toEqual(["legacy"]);
  });
});
