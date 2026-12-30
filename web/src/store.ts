/**
 * Single reactive store — ALL of the UI state lives here (one `reactive`),
 * and every mutation goes through the PENDING queue drained by `Ctrl+S`: no
 * PATCH on blur, ever. The local mirror (Document ↔ Grid) is immediate.
 * v0.1.5 — Split View, links, attributes (rationale/ord/review), kind filter.
 * v0.1.6 — shared cache `bodies` (real grid bodies), `uidmap`
 * (composite UIDs), `doctree` (Oxynote-style tree), section renaming.
 */
import { ref, reactive, computed } from "vue";
import { api, routing, type PendingEdit, type ItemDto, type DocView, type BootstrapDto, type LinkDto, type LinkRelDto, type CompareDto, type CompareField, type CompareSegment } from "./api";

/** v0.1.8 — last opened document, restored at boot: an F5 (typical
 * after filing a document) no longer switches the current document. */
const DOC_KEY = "tessagraph.docId";

export type ViewName = "document" | "grid" | "diagram";

/** Split View secondary panel state. */
export interface SplitState {
  open: boolean;
  docId: string;
  view: ViewName;
  selectedId: string | null;
  doc: DocView | null;
  folio: number;
}

/** Pending link: the COMPLETE list of the item's links (the server PATCH
 * replaces the list), stacked in the PENDING queue (Ctrl+S). */
export interface PendingLink {
  id: string;
  links: LinkDto[];
  baseRevision: number;
}

/** Attributs en attente (rationale, ord, revue…). */
export interface PendingAttr {
  id: string;
  attrs: Record<string, string>;
  baseRevision: number;
}

/** v0.1.8 — nested workspace of the tree (GET/PUT /api/doctree):
 * recursive tree — documents (`docs`) and sub-workspaces (`children`)
 * live under their workspace; filing is purely organizational and
 * ne perd jamais de document. */
export interface DoctreeNode {
  id: string;
  name: string;
  docs: string[];
  children: DoctreeNode[];
}

/** v0.1.7 — inline compare mode (JSON redline) in the Document View. */
export interface CompareState {
  from: string;
  to: string;
  data: CompareDto | null;
  baselineView: boolean;
}

/** v0.1.7 — card diff state (Document View in compare mode). */
export interface CmpInfo {
  state: "added" | "removed" | "changed";
  fields?: CompareField[];
  segments?: CompareSegment[];
}

interface StoreState {
  boot: BootstrapDto | null;
  doc: DocView | null;
  // v0.1.11 — multi-projets
  projectId: string;
  projects: { id: string; name: string; default?: boolean }[];
  multiProjectMode: boolean;
  projectGuard: { target: string } | null;
  projectModalOpen: boolean;
  items: ItemDto[]; // grid mirror (same items as the document)
  bodies: Record<string, string>; // v0.1.6: real bodies (grid statement + cards)
  uidmap: Record<string, string>; // v0.1.6: id -> composite UID (type-context-number)
  doctree: { nodes: DoctreeNode[] }; // v0.1.8: nested workspaces
  view: ViewName;
  docId: string;
  selectedId: string | null;
  leftOpen: boolean;
  rightOpen: boolean;
  split: SplitState;
  savedSides: { left: boolean; right: boolean } | null;
  linkRels: LinkRelDto[];
  pending: PendingEdit[];
  pendingLinks: PendingLink[];
  pendingAttrs: PendingAttr[];
  saving: boolean;
  status: string;
  paper: "a3" | "a4";
  folio: number;
  zoom: number;
  statusFilter: string;
  kindFilter: string;
  searchOpen: boolean;
  dataMenuOpen: boolean;
  redlineOpen: boolean;
  importOpen: boolean;
  /** v0.1.7 — Grid View scope: current document or all. */
  gridScope: "doc" | "all";
  compare: CompareState | null;
}

export const store = reactive<StoreState>({
  boot: null,
  doc: null,
  items: [],
  projectId: "",
  projects: [],
  multiProjectMode: false,
  projectGuard: null,
  projectModalOpen: false,
  bodies: {},
  uidmap: {},
  doctree: { nodes: [] },
  view: "document",
  docId: "",
  selectedId: null,
  leftOpen: true,
  rightOpen: true,
  split: { open: false, docId: "", view: "grid", selectedId: null, doc: null, folio: 0 },
  savedSides: null,
  linkRels: [],
  pending: [],
  pendingLinks: [],
  pendingAttrs: [],
  saving: false,
  status: "",
  paper: "a3",
  folio: 0,
  zoom: 1,
  statusFilter: "",
  kindFilter: "",
  searchOpen: false,
  dataMenuOpen: false,
  redlineOpen: false,
  importOpen: false,
  gridScope: "doc",
  compare: null,
});

/** Local mirror: the item selected in the main panel, all views. */
export const selectedItem = computed<ItemDto | null>(
  () => store.items.find((i) => i.id === store.selectedId) ?? null,
);

/** Local mirror: the item selected in the secondary panel (split). */
export const splitItem = computed<ItemDto | null>(
  () => store.items.find((i) => i.id === store.split.selectedId) ?? null,
);

/** Composite UID (`type-context-number`, same as the exported PDF) — falls
 * back to `id` when the item has no entry in /api/uidmap. */
export function uidOf(id: string): string {
  return store.uidmap[id] || id;
}


/** Stacks an edit (deduped by id+field, the last one wins). */
export function pushEdit(id: string, field: string, value: string, baseRevision: number): void {
  store.pending = [
    ...store.pending.filter((e) => !(e.id === id && e.field === field)),
    { id, field, value, baseRevision },
  ];
}

/** Attributs : fusion locale + file PENDING (un PATCH par objet au save). */
export function pushAttr(id: string, patch: Record<string, string>): void {
  const item = store.items.find((i) => i.id === id);
  if (!item) return;
  const existing = store.pendingAttrs.find((p) => p.id === id);
  const merged = { ...(existing?.attrs ?? {}), ...patch };
  applyLocalAttr(id, patch);
  store.pendingAttrs = [
    ...store.pendingAttrs.filter((p) => p.id !== id),
    { id, attrs: merged, baseRevision: item.revision },
  ];
}

/** Stacks a link `id --rel--> to`: immediate local mirror + PENDING. */
export function pushLinks(id: string, rel: string, to: string): void {
  const item = store.items.find((i) => i.id === id);
  if (!item) return;
  const cur = item.links ?? [];
  if (cur.some((l) => l.rel === rel && l.to === to)) {
    store.status = "Link already present";
    return;
  }
  applyLocalLink(id, [...cur, { rel, to }]);
  store.pendingLinks = [
    ...store.pendingLinks.filter((p) => p.id !== id),
    { id, links: cur.concat({ rel, to }), baseRevision: item.revision },
  ];
}

/** Removal of an outgoing link: same mechanism (full list sent).
 * Missing link -> no-op: no PENDING entry for a PATCH that would
 * change nothing (defect found by the test, fixed here). */
export function removeLink(id: string, rel: string, to: string): void {
  const item = store.items.find((i) => i.id === id);
  if (!item) return;
  const cur = item.links ?? [];
  const links = cur.filter((l) => !(l.rel === rel && l.to === to));
  if (links.length === cur.length) return;
  applyLocalLink(id, links);
  store.pendingLinks = [
    ...store.pendingLinks.filter((p) => p.id !== id),
    { id, links, baseRevision: item.revision },
  ];
}

/** Immediate local mirror: the edit is visible in ALL views
 * (grid `store.items` AND the items of both documents' sections). */
export function applyLocal(id: string, field: string, value: string): void {
  const item = store.items.find((i) => i.id === id);
  if (item && field in item) {
    (item as unknown as Record<string, string>)[field] = value;
  }
  for (const doc of [store.doc, store.split.doc]) {
    for (const sec of doc?.sections ?? []) {
      const it = sec.items.find((i) => i.id === id);
      if (it) (it as unknown as Record<string, string>)[field] = value;
    }
  }
}

/** Local mirror of links (Document ↔ Grid, two panels). */
export function applyLocalLink(id: string, links: LinkDto[]): void {
  const item = store.items.find((i) => i.id === id);
  if (item) item.links = links;
  for (const doc of [store.doc, store.split.doc]) {
    for (const sec of doc?.sections ?? []) {
      const it = sec.items.find((i) => i.id === id);
      if (it) it.links = links;
    }
  }
}

/** Local mirror of attributes. */
export function applyLocalAttr(id: string, patch: Record<string, string>): void {
  const item = store.items.find((i) => i.id === id);
  if (item) item.attrs = { ...(item.attrs ?? {}), ...patch };
  for (const doc of [store.doc, store.split.doc]) {
    for (const sec of doc?.sections ?? []) {
      const it = sec.items.find((i) => i.id === id);
      if (it) it.attrs = { ...(it.attrs ?? {}), ...patch };
    }
  }
}

/** Reordering: swaps `attrs.ord` with the neighbour (up / down). */
export function moveItem(id: string, dir: -1 | 1): void {
  for (const doc of [store.doc, store.split.doc]) {
    if (!doc) continue;
    for (const sec of doc.sections) {
      const idx = sec.items.findIndex((i) => i.id === id);
      const j = idx + dir;
      if (idx < 0 || j < 0 || j >= sec.items.length) continue;
      const a = sec.items[idx]!;
      const b = sec.items[j]!;
      const ordA = a.attrs?.ord ?? String(idx).padStart(3, "0");
      const ordB = b.attrs?.ord ?? String(j).padStart(3, "0");
      pushAttr(a.id, { ord: ordB });
      pushAttr(b.id, { ord: ordA });
      // Immediate local reorder.
      sec.items.splice(idx, 1, b);
      sec.items.splice(j, 1, a);
      return;
    }
  }
}

/** v0.1.6 — In-place section renaming: the `section` field queued in
 * PENDING for ALL the section's items (one Ctrl+S persists everything). */
export function pushSectionRename(section: string, name: string): void {
  for (const doc of [store.doc, store.split.doc]) {
    for (const sec of doc?.sections ?? []) {
      if (sec.name !== section) continue;
      for (const it of sec.items) {
        applyLocal(it.id, "section", name);
        pushEdit(it.id, "section", name, it.revision);
      }
    }
  }
}

/** Coalescing: one PATCH per item, fields merged. */
export function coalesce(): Map<string, { base: number; fields: Record<string, string> }> {
  const byId = new Map<string, { base: number; fields: Record<string, string> }>();
  for (const e of store.pending) {
    const cur = byId.get(e.id) ?? { base: e.baseRevision, fields: {} };
    cur.fields[e.field] = e.value;
    byId.set(e.id, cur);
  }
  return byId;
}

/** Sending the queue (Ctrl+S / button) — on failure, PENDING is kept. */
export async function saveNow(): Promise<void> {
  if (store.saving) return;
  if (store.pending.length + store.pendingLinks.length + store.pendingAttrs.length === 0) return;
  store.saving = true;
  const batch = [...store.pending];
  const batchLinks = [...store.pendingLinks];
  const batchAttrs = [...store.pendingAttrs];
  try {
    // ONE PATCH per item: scalars + links + attributes merged
    // (two successive calls would move the revision in between).
    const linkById = new Map(batchLinks.map((pl) => [pl.id, pl]));
    const attrById = new Map(batchAttrs.map((pa) => [pa.id, pa]));
    const ids = new Set([...coalesce().keys(), ...linkById.keys(), ...attrById.keys()]);
    for (const id of ids) {
      const scalar = coalesce().get(id);
      const pl = linkById.get(id);
      const pa = attrById.get(id);
      const base = pl?.baseRevision ?? pa?.baseRevision ?? scalar?.base ?? 0;
      await api.patch(id, {
        actor: "local",
        base_revision: base,
        ...(scalar ? scalar.fields : {}),
        ...(pl ? { links: pl.links } : {}),
        ...(pa ? { attrs: pa.attrs } : {}),
      });
    }
    store.pending = store.pending.filter((e) => !batch.some((b) => b.id === e.id && b.field === e.field));
    store.pendingLinks = store.pendingLinks.filter((p) => !batchLinks.some((b) => b.id === p.id));
    store.pendingAttrs = store.pendingAttrs.filter((p) => !batchAttrs.some((b) => b.id === p.id));
    store.status = `Saved: ${batch.length + batchLinks.length + batchAttrs.length} edit(s)`;
    await refreshDoc();
    if (store.split.open) await refreshSplit();
  } catch (err) {
    // PENDING kept: the user can retry (zero-loss rule).
    store.status = `Failed: ${err instanceof Error ? err.message : String(err)} — edits kept`;
  } finally {
    store.saving = false;
  }
}

export function cancelPending(): void {
  const n = store.pending.length + store.pendingLinks.length + store.pendingAttrs.length;
  store.pending = [];
  store.pendingLinks = [];
  store.pendingAttrs = [];
  store.status = `Edits discarded (${n})`;
}

/** Real bodies (markdown) — shared Document ↔ Grid cache (v0.1.6).
 * v0.1.15: bodies come from the DocView (sections ALREADY loaded with
 * body_md) — NO per-item GET at boot anymore: on the load corpus
 * (20,000 items), the storm of individual requests (~2 s/item server-side,
 * 404s during the initial indexing) saturates the server and breaks
 * the boot. Bounded fallback: individual GET for the rare document items
 * whose body the DocView would not carry. */
async function loadBodies(): Promise<void> {
  const next: Record<string, string> = { ...store.bodies };
  const missing: string[] = [];
  for (const doc of [store.doc, store.split.doc]) {
    for (const sec of doc?.sections ?? []) {
      for (const it of sec.items as (ItemDto & { body_md?: string })[]) {
        if (typeof it.body_md === "string") next[it.id] = it.body_md;
        else missing.push(it.id);
      }
    }
  }
  await Promise.all(
    missing.slice(0, 32).map(async (id) => {
      try {
        next[id] = (await api.item(id)).body_md ?? "";
      } catch {
        next[id] = "";
      }
    }),
  );
  store.bodies = next;
}

/** Composite UIDs (reloaded at boot AND after each Ctrl+S / creation). */
export async function loadUidmap(): Promise<void> {
  store.uidmap = await api.uidmap().catch(() => ({}) as Record<string, string>);
}

/** v0.1.8 — nested workspaces (GET /api/doctree, recursive `nodes`
 * format; the server normalized the legacy `folders` format). */
function normalizeNode(raw: unknown): DoctreeNode {
  const o = (raw ?? {}) as Record<string, unknown>;
  return {
    id: String(o.id ?? ""),
    name: String(o.name ?? ""),
    docs: Array.isArray(o.docs) ? o.docs.map(String) : [],
    children: Array.isArray(o.children) ? o.children.map(normalizeNode) : [],
  };
}

export async function loadDoctree(): Promise<void> {
  const t = await api.doctree().catch(() => null);
  store.doctree = { nodes: (t?.nodes ?? []).map(normalizeNode) };
}

/** All paths of the tree (the documents' selector):
 * `System`, `System / Tests`, ... */
export function doctreePaths(): { id: string; label: string }[] {
  const out: { id: string; label: string }[] = [];
  const walk = (ns: DoctreeNode[], prefix: string): void => {
    for (const n of ns) {
      const label = prefix ? `${prefix} / ${n.name}` : n.name;
      out.push({ id: n.id, label });
      walk(n.children, label);
    }
  };
  walk(store.doctree.nodes, "");
  return out;
}

/** Documents filed in a node, all levels included. */
export function allNodeDocs(): Set<string> {
  const out = new Set<string>();
  const walk = (ns: DoctreeNode[]): void => {
    for (const n of ns) {
      n.docs.forEach((d) => out.add(d));
      walk(n.children);
    }
  };
  walk(store.doctree.nodes);
  return out;
}

export function findNode(id: string, ns: DoctreeNode[] = store.doctree.nodes): DoctreeNode | null {
  for (const n of ns) {
    if (n.id === id) return n;
    const hit = findNode(id, n.children);
    if (hit) return hit;
  }
  return null;
}

/** Persisting the tree (PUT /api/doctree) then reloading. */
export async function saveDoctree(): Promise<void> {
  try {
    await api.putDoctree({ nodes: store.doctree.nodes });
  } catch (err) {
    store.status = `Doctree rejected: ${err instanceof Error ? err.message : String(err)}`;
  }
  await loadDoctree();
}

/** New workspace: under `parentId`, or at the root when empty. */
export async function addWorkspaceNode(parentId: string, name: string): Promise<void> {
  const node: DoctreeNode = {
    id: `ws-${Date.now().toString(36)}-${Math.floor(Math.random() * 1e6).toString(36)}`,
    name,
    docs: [],
    children: [],
  };
  const parent = parentId ? findNode(parentId) : null;
  if (parent) parent.children = [...parent.children, node];
  else store.doctree.nodes = [...store.doctree.nodes, node];
  await saveDoctree();
}

/** Moves a document into a workspace (id) or "Unclassified" (""). */
export async function moveDocToNode(docId: string, targetId: string): Promise<void> {
  const strip = (ns: DoctreeNode[]): void => {
    for (const n of ns) {
      n.docs = n.docs.filter((d) => d !== docId);
      strip(n.children);
    }
  };
  strip(store.doctree.nodes);
  if (targetId) {
    const target = findNode(targetId);
    if (target) target.docs = [...target.docs, docId];
  }
  await saveDoctree();
}

/** Removes a workspace: its documents move up to the parent (or to root
 * "Unclassified") and its sub-workspaces to the parent level — never
 * losing a document. */
export async function removeWorkspaceNode(id: string): Promise<void> {
  const cut = (ns: DoctreeNode[], parentDocs: string[] | null): DoctreeNode[] => {
    const out: DoctreeNode[] = [];
    for (const n of ns) {
      if (n.id === id) {
        if (parentDocs) n.docs.forEach((d) => parentDocs.push(d));
        out.push(...n.children);
        continue;
      }
      out.push({ ...n, children: cut(n.children, n.docs) });
    }
    return out;
  };
  store.doctree.nodes = cut(store.doctree.nodes, null);
  await saveDoctree();
  store.status = "Workspace removed — documents and sub-workspaces moved up (nothing is lost)";
}

/** v0.1.8 — opens a document (sidebar, palette...) and remembers the last
 * one opened (restored at boot, stable F5). */
export async function openDoc(id: string): Promise<void> {
  store.docId = id;
  store.selectedId = null;
  store.folio = 0;
  await refreshDoc();
}

/** Titre d'un document (repli : son id). */
export function docTitle(id: string): string {
  return store.boot?.docs.find((d) => d.id === id)?.title ?? id;
}

/** v0.1.7 — enables the inline compare mode (baseline -> worktree). */
export async function loadCompare(from: string): Promise<void> {
  const data = await api.redlineJson(store.docId, from, "worktree");
  store.compare = { from, to: "worktree", data, baselineView: false };
}

/** Exits the compare mode. */
export function exitCompare(): void {
  store.compare = null;
}

/** Loading / reloading of the main document (after Ctrl+S, nav) —
 * the grid (shared mirror) is reloaded along with it, so the base
 * revisions stay correct from one save to the next. v0.1.6: bodies +
 * uidmap follow (real grid statement, up-to-date UIDs). */
export async function refreshDoc(): Promise<void> {
  if (!store.docId) return;
  // v0.1.8 — the current document survives an F5 (stable grid).
  try {
    localStorage.setItem(DOC_KEY, store.docId);
  } catch {
    /* storage unavailable: fall back to the first document */
  }
  store.doc = await api.docView(store.docId);
  const grid = await api.itemsAll();
  store.items = grid.items;
  await Promise.all([loadBodies(), loadUidmap()]);
}

/** Loading / reloading of the secondary panel's document (split). */
export async function refreshSplit(): Promise<void> {
  if (!store.split.docId) return;
  store.split.doc = await api.docView(store.split.docId);
}

/** Full store reload WITHOUT a page reload (after an Excel import:
 * bootstrap, current document, grid mirror, split). */
export async function refreshAll(): Promise<void> {
  store.boot = await api.bootstrap();
  if (!store.docId) store.docId = store.boot.docs[0]?.id ?? "";
  await refreshDoc();
  if (store.split.open) await refreshSplit();
  await loadDoctree();
}

/** Opening / closing the Split View: automatic collapse of the side
 * panels ◧/◨ on screens ≤ 1440px, restored on close. */
export function toggleSplit(): void {
  if (!store.split.open) {
    store.savedSides = { left: store.leftOpen, right: store.rightOpen };
    if (window.innerWidth <= 1440) {
      store.leftOpen = false;
      store.rightOpen = false;
    }
    if (!store.split.docId) {
      store.split.docId = store.boot?.docs.find((d) => d.id !== store.docId)?.id ?? store.docId;
    }
    store.split.selectedId = null;
    store.split.folio = 0;
    store.split.open = true;
    void refreshSplit();
    store.status = "Split View: two panels, one PENDING queue";
  } else {
    store.split.open = false;
    if (store.savedSides) {
      store.leftOpen = store.savedSides.left;
      store.rightOpen = store.savedSides.right;
      store.savedSides = null;
    }
    store.status = "Split View closed";
  }
}

/** Bootstrapping: bootstrap + first document + link vocabulary. */
const PROJECT_KEY = "tessagraph.projectId";

/** v0.1.11 — a failing boot (fetch aborted twice on wedged sockets) must
 * never leave the UI stuck in `status:""` with no way out: an automatic
 * retry (replays on a healthy socket proved they repair the wedge), then
 * an honest error status if it persists. */
export async function boot(forceProject?: string): Promise<void> {
  try {
    await bootInner(forceProject);
  } catch (err1) {
    store.status = "Reloading…";
    try {
      await bootInner(forceProject);
    } catch {
      store.status = `Loading error: ${String(err1).slice(0, 80)}`;
    }
  }
}

async function bootInner(forceProject?: string): Promise<void> {
  // v0.1.11 — project list (unscoped) + persisted selection; all following
  // requests go under /api/p/<projectId>/....
  store.status = "";
  const prj = await api.projects();
  store.projects = prj.projects;
  store.multiProjectMode = prj.multi_project_mode;
  const savedProj = (() => {
    try {
      return localStorage.getItem(PROJECT_KEY) ?? "";
    } catch {
      return "";
    }
  })();
  store.projectId =
    forceProject ??
    (prj.projects.some((p) => p.id === savedProj) ? savedProj : prj.default_id);
  routing.projectId = store.projectId;
  store.boot = await api.bootstrap();
  // v0.1.8 — restores the last opened document if it still exists: the
  // "current document" grid shows the same document as before the F5.
  const saved = (() => {
    try {
      return localStorage.getItem(DOC_KEY) ?? "";
    } catch {
      return "";
    }
  })();
  store.docId = store.boot.docs.some((d) => d.id === saved) ? saved : store.boot.docs[0]?.id ?? "";
  store.split.docId = store.boot.docs[1]?.id ?? store.docId;
  await refreshDoc(); // v0.1.15: doc + exhaustive grid mirror (itemsAll) loaded ONCE here
  store.linkRels = (await api.linkrels().catch(() => null))?.rows ?? [];
  await Promise.all([loadDoctree()]);
  store.status = "Ready";
}

/** v0.1.11 — synthetic document (e.g. TRC): read-only on the UI side. */
export const docSynthetic = computed(
  () => !!store.boot?.docs.find((d) => d.id === store.docId)?.synthetic,
);

/** v0.1.11 — project switch with a PENDING guard (never a silent
 * loss): non-empty queue -> modal (save / discard / stay). */
export function switchProject(id: string): void {
  if (id === store.projectId || !id) return;
  if (store.pending.length + store.pendingLinks.length + store.pendingAttrs.length > 0) {
    store.projectGuard = { target: id };
    return;
  }
  void doSwitchProject(id);
}

/** Effective switch: resets PENDING/split/compare, full scoped re-boot. */
export async function doSwitchProject(id: string): Promise<void> {
  cancelPending();
  store.projectGuard = null;
  store.split.open = false;
  store.compare = null;
  store.view = "document";
  store.docId = "";
  store.projectId = id;
  routing.projectId = id;
  try {
    localStorage.setItem(PROJECT_KEY, id);
  } catch {
    /* storage unavailable */
  }
  store.status = `Loading project ${id}…`;
  await boot(id);
}

/** Global shortcuts Ctrl+S / Ctrl+K / Alt+S — wired in App.vue. */
export const pendingCount = computed(
  () => store.pending.length + store.pendingLinks.length + store.pendingAttrs.length,
);

// ===== v0.1.20 — item clipboard + trash =====
export const clipboard = ref<{ id: string; mode: "copy" | "cut" } | null>(null);

export async function copyItem(id: string): Promise<void> {
  clipboard.value = { id, mode: "copy" };
  store.status = `${id} copied — "Paste" will duplicate it`;
}

export async function trashItem(id: string): Promise<void> {
  await api.trashMove("item", id);
  await refreshAll();
  store.status = `${id} moved to trash (restorable)`;
}

export async function restoreFromTrash(kind: "item" | "doc", id: string): Promise<void> {
  await api.trashRestore(kind, id);
  await refreshAll();
  store.status = `${id} restored`;
}

export async function cutItem(id: string): Promise<void> {
  clipboard.value = { id, mode: "cut" };
  await trashItem(id);
  store.status = `${id} cut — "Paste" will recreate it (trash keeps the original)`;
}

export async function pasteItem(): Promise<void> {
  const c = clipboard.value;
  if (!c) {
    store.status = "Clipboard empty";
    return;
  }
  const nid = await api.duplicateItem(c.id);
  if (c.mode === "cut") clipboard.value = null;
  store.selectedId = nid;
  await refreshAll();
  store.status = `Pasted from ${c.id} -> ${nid}`;
}

/** v0.1.20 — trash a document (restorable from the sidebar). */
export async function trashDoc(id: string): Promise<void> {
  await api.trashMove("doc", id);
  await refreshAll();
  store.status = `${id} moved to trash (restorable)`;
}
