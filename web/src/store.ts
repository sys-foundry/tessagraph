/**
 * Single reactive store — ALL of the UI state lives here (one `reactive`),
 * and every mutation goes through the PENDING queue drained by `Ctrl+S`: no
 * PATCH on blur, ever. The local mirror (Document ↔ Grid) is immediate.
 * v0.1.5 — Split View, links, attributes (rationale/ord/review), kind filter.
 * v0.1.6 — shared cache `bodies` (real grid bodies), `uidmap`
 * (composite UIDs), `doctree` (Oxynote-style tree), section renaming.
 * Only what is on screen is loaded: a project can hold a million items.
 */
import { ref, reactive, computed, toRaw } from "vue";
import { session } from "./session";
import { api, routing, HttpError, type PatchConflictDto, type PendingEdit, type ItemDto, type ItemFullDto, type DocView, type BootstrapDto, type LinkDto, type LinkRelDto, type CompareDto, type CompareField, type CompareSegment, type ProjectInfoDto, type ProjectsDto, type Role } from "./api";

/** v0.1.8 — last opened document, restored at boot: an F5 (typical
 * after filing a document) no longer switches the current document. */
const DOC_KEY = "tessagraph.docId";

/** Views of a document. */
export type ViewName = "document" | "grid" | "diagram";
/** What the main panel can show. */
export type MainView = ViewName | "home" | "trace";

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
  /** The links that were added or removed here: `links` says which. One that
   * is touched again is a new object. */
  touched: LinkDto[];
  baseRevision: number;
  refused?: string;
}

/** Waiting attributes (rationale, ord, review…) of an item that were edited on
 * the same revision. */
export interface PendingAttr {
  id: string;
  attrs: Record<string, string>;
  baseRevision: number;
  refused?: string;
}

/** v0.1.8 — nested workspace of the tree (GET/PUT /api/doctree):
 * recursive tree — documents (`docs`) and sub-workspaces (`children`)
 * live under their workspace; filing is purely organizational and
 * never loses a document. */
export interface DoctreeNode {
  id: string;
  name: string;
  docs: string[];
  children: DoctreeNode[];
}

/** v0.1.7 — inline compare mode (JSON redline) in the Document View. */
export interface CompareState {
  /** Document that is compared: the other panel does not show it. */
  docId: string;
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
  projects: ProjectInfoDto[];
  multiProjectMode: boolean;
  projectGuard: { target: string } | null;
  projectModalOpen: boolean;
  /** Rows that are loaded: those of the open documents, those that the grid of
   * all items has read so far, and the selected items. Never the project. */
  items: ItemDto[];
  /** Grid of all items: rows that match its filters, and how many were read. */
  listed: { total: number; loaded: number };
  /** Item to bring into view, once its document is on screen. */
  reveal: { id: string } | null;
  bodies: Record<string, string>; // v0.1.6: real bodies (grid statement + cards)
  bodyRevs: Record<string, number>; // revision that each statement was read at
  uidmap: Record<string, string>; // v0.1.6: id -> composite UID (type-context-number)
  doctree: { nodes: DoctreeNode[] }; // v0.1.8: nested workspaces
  view: MainView;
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
  helpOpen: boolean;
  /** The administration takes the whole window. */
  adminOpen: boolean;
  /** Page of the administration on screen. */
  adminPage: string;
  dataMenuOpen: boolean;
  redlineOpen: boolean;
  importOpen: boolean;
  /** v0.1.7 — Grid View scope: current document or all. */
  gridScope: "doc" | "all";
  compare: CompareState | null;
}

/** Whether the window has at least this width (the unit tests have no window). */
const wide = (px: number): boolean => typeof window === "undefined" || window.innerWidth >= px;

export const store = reactive<StoreState>({
  boot: null,
  doc: null,
  items: [],
  listed: { total: 0, loaded: 0 },
  reveal: null,
  projectId: "",
  projects: [],
  multiProjectMode: false,
  projectGuard: null,
  projectModalOpen: false,
  bodies: {},
  bodyRevs: {},
  uidmap: {},
  doctree: { nodes: [] },
  view: "document",
  docId: "",
  selectedId: null,
  // On a narrow screen, the text comes first.
  leftOpen: wide(1024),
  rightOpen: wide(1200),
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
  helpOpen: false,
  adminOpen: false,
  adminPage: "general",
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
 * back to `id` when the item is not loaded. */
export function uidOf(id: string): string {
  return store.uidmap[id] || id;
}


// ===== Local mirror and PENDING queue =====
//
// An edit is shown at once in every view (the mirror) and waits in the queue
// until Ctrl+S. The value that the server holds is remembered at the first
// edit, so that cancelling, or typing it back, returns to it.

const originals = new Map<string, { id: string; name: string; value: unknown }>();

function remember(id: string, name: string, value: unknown): void {
  const key = `${id}\n${name}`;
  if (!originals.has(key)) originals.set(key, { id, name, value });
}

/** Whether an edit of that field waits. */
function waits(id: string, name: string): boolean {
  if (name === "links") return store.pendingLinks.some((p) => p.id === id);
  if (name.startsWith("attr:")) return store.pendingAttrs.some((p) => p.id === id && name.slice(5) in p.attrs);
  return store.pending.some((e) => e.id === id && e.field === name);
}

/** Forgets the values whose edit no longer waits. */
function prune(): void {
  for (const [key, o] of originals) if (!waits(o.id, o.name)) originals.delete(key);
}

/** The documents that are loaded: main panel, then secondary panel. */
function loadedDocs(): DocView[] {
  return [store.doc, store.split.doc].filter((d): d is DocView => d !== null);
}

/** Every copy of an item in the store: grid row and cards. */
function copies(id: string): ItemDto[] {
  const row = store.items.find((i) => i.id === id);
  const cards = loadedDocs().flatMap((d) => d.sections.flatMap((s) => s.items.filter((i) => i.id === id)));
  return row ? [row, ...cards] : cards;
}

/** Project that is about to open, while the last request of the former one is
 * waited for: an edit made then would be sent to the wrong project. */
let switchingTo: string | null = null;

/** An item that may be edited: the rows of a table are read-only. */
function editable(id: string): ItemDto | null {
  const item = copies(id)[0];
  if (!item) return null;
  if (switchingTo !== null) {
    store.status = "Switching projects: this edit was not taken";
    return null;
  }
  if (!can("author")) {
    store.status = "You can read this project, not change it";
    return null;
  }
  if (item.readonly) {
    store.status = `${id} comes from a table: edit the file, or import it again`;
    return null;
  }
  return item;
}

/** Base of an edit that replaces one already waiting: what its author first
 * saw, unless the server refused it, in which case they have now seen why. */
function baseOf(previous: { baseRevision: number; refused?: string } | undefined, revision: number): number {
  return previous && !previous.refused ? Math.min(previous.baseRevision, revision) : revision;
}

/** Stacks an edit (deduped by id+field, the last one wins). */
export function pushEdit(id: string, field: string, value: string, baseRevision: number): void {
  const same = (e: PendingEdit): boolean => e.id === id && e.field === field;
  const base = baseOf(store.pending.find(same), baseRevision);
  store.pending = [...store.pending.filter((e) => !same(e)), { id, field, value, baseRevision: base }];
}

/** Current value of a scalar field, the statement included. */
function valueOf(item: ItemDto, field: string): string {
  if (field === "body_md") return store.bodies[item.id] ?? "";
  return String((item as unknown as Record<string, unknown>)[field] ?? "");
}

/** Edits a scalar field: mirror and queue. Returns whether it was taken. */
export function editField(id: string, field: string, value: string): boolean {
  const item = editable(id);
  if (!item) return false;
  remember(id, field, valueOf(item, field));
  applyLocal(id, field, value);
  // While a former value of the field is on its way, the server is about to
  // hold that one: going back is then an edit like any other.
  const sent = inFlight?.id === id && inFlight.edits.some((e) => e.field === field);
  if (!sent && originals.get(`${id}\n${field}`)?.value === value) {
    // Back to what the server holds: nothing left to save.
    store.pending = store.pending.filter((e) => !(e.id === id && e.field === field));
    prune();
    return true;
  }
  // A statement can be older than its row: it says what its author saw.
  pushEdit(id, field, value, field === "body_md" ? (store.bodyRevs[id] ?? item.revision) : item.revision);
  return true;
}

/** One waiting attribute. */
interface AttrEdit {
  id: string;
  key: string;
  value: string;
  base: number;
  refused?: string | undefined;
}

const attrEdits = (): AttrEdit[] =>
  store.pendingAttrs.flatMap((p) =>
    Object.entries(p.attrs).map(([key, value]) => ({ id: p.id, key, value, base: p.baseRevision, refused: p.refused })),
  );

/** The queue groups the attributes of an item, but each one keeps the revision
 * that its author saw: a key never moves the base of another. */
function setAttrEdits(edits: AttrEdit[]): void {
  const groups = new Map<string, PendingAttr>();
  for (const { id, key, value, base, refused } of edits) {
    const name = JSON.stringify([id, base, refused ?? ""]);
    const group = groups.get(name) ?? { id, attrs: {}, baseRevision: base, ...(refused ? { refused } : {}) };
    group.attrs[key] = value;
    groups.set(name, group);
  }
  store.pendingAttrs = [...groups.values()];
}

/** Attributes: local merge + PENDING queue (one PATCH per item on save). */
export function pushAttr(id: string, patch: Record<string, string>): boolean {
  const item = editable(id);
  if (!item) return false;
  for (const key of Object.keys(patch)) remember(id, `attr:${key}`, item.attrs?.[key]);
  applyLocalAttr(id, patch);
  const waiting = attrEdits();
  const others = waiting.filter((e) => e.id !== id || !(e.key in patch));
  const added = Object.entries(patch).map(([key, value]): AttrEdit => {
    const former = waiting.find((e) => e.id === id && e.key === key);
    const previous = former && { baseRevision: former.base, ...(former.refused ? { refused: former.refused } : {}) };
    return { id, key, value, base: baseOf(previous, item.revision) };
  });
  setAttrEdits([...others, ...added]);
  return true;
}

const sameLink = (a: LinkDto, b: LinkDto): boolean => a.rel === b.rel && a.to === b.to;
const without = (from: LinkDto[], links: LinkDto[]): LinkDto[] =>
  from.filter((l) => !links.some((other) => sameLink(l, other)));

/** The waiting links over what the server now holds: those that were touched
 * here are as they were left, the others are as the server has them. It holds
 * whether or not the server already has a part of the edits. */
function rebased(p: PendingLink, fresh: ItemDto): PendingLink {
  if (p === inFlight?.links || fresh.revision < p.baseRevision) return p;
  const held = fresh.links ?? [];
  const kept = without(held, without(p.touched, p.links));
  const added = without(p.links.filter((l) => p.touched.some((t) => sameLink(l, t))), kept);
  return { ...p, links: [...kept, ...added], baseRevision: fresh.revision };
}

/** Queues the list of an item in which one link was added or removed. */
function queueLinks(item: ItemDto, links: LinkDto[], changed: LinkDto): void {
  const existing = store.pendingLinks.map(toRaw).find((p) => p.id === item.id);
  const touched = [...without(existing?.touched ?? [], [changed]), changed];
  remember(item.id, "links", item.links ?? []);
  applyLocalLink(item.id, links);
  store.pendingLinks = [
    ...store.pendingLinks.filter((p) => p.id !== item.id),
    { id: item.id, links, touched, baseRevision: baseOf(existing, item.revision) },
  ];
}

/** Stacks a link `id --rel--> to`: immediate local mirror + PENDING. */
export function pushLinks(id: string, rel: string, to: string): void {
  const item = editable(id);
  if (!item) return;
  const cur = item.links ?? [];
  if (cur.some((l) => l.rel === rel && l.to === to)) {
    store.status = "Link already present";
    return;
  }
  queueLinks(item, [...cur, { rel, to }], { rel, to });
}

/** Removal of an outgoing link: same mechanism (full list sent).
 * Missing link -> no-op: no PENDING entry for a PATCH that would
 * change nothing (defect found by the test, fixed here). */
export function removeLink(id: string, rel: string, to: string): void {
  const item = editable(id);
  if (!item) return;
  const cur = item.links ?? [];
  const links = cur.filter((l) => !(l.rel === rel && l.to === to));
  if (links.length === cur.length) return;
  queueLinks(item, links, { rel, to });
}

/** Whether edits of that item are not saved yet. */
function unsaved(id: string): boolean {
  return [...store.pending, ...store.pendingLinks, ...store.pendingAttrs].some((e) => e.id === id);
}

/** Whether what is on screen is what the server just gave: the type, the title,
 * the statement and the attributes, which are what a decision is about. */
function onScreen(shown: ItemDto, read: ItemFullDto): boolean {
  const attrs = (i: ItemDto): string => JSON.stringify(Object.entries(i.attrs ?? {}).sort(([a], [b]) => (a < b ? -1 : 1)));
  return (
    shown.kind === read.kind &&
    shown.title === read.title &&
    store.bodies[shown.id] === read.body_md &&
    attrs(shown) === attrs(read)
  );
}

/** Shows an item as the server just gave it, in every view. */
function show(read: ItemFullDto): void {
  for (const copy of copies(read.id)) Object.assign(copy, read);
  store.bodies[read.id] = read.body_md;
  store.bodyRevs[read.id] = read.revision;
}

/** Records a decision on what is on screen. It goes to the server at once: a
 * decision that waits with the edits could be lost with them. */
export async function decide(item: ItemDto, meaning: "reviewed" | "approved" | "rejected"): Promise<boolean> {
  const { id } = item;
  const project = store.projectId;
  const waits = (): boolean => {
    if (unsaved(id)) store.status = `Save your edits of ${id} before you decide`;
    return unsaved(id);
  };
  if (waits()) return false;
  try {
    const read = await api.item(id);
    if (project !== store.projectId || waits()) return false;
    const same = onScreen(copies(id)[0] ?? item, read);
    show(read);
    if (!same) {
      store.status = `${id} has changed since it was shown: read it again before you decide`;
      return false;
    }
    await api.addApproval({ item: id, actor: "local", meaning, seen: read.content });
    store.status = `${id} r${read.revision}: ${meaning}`;
    return true;
  } catch (err) {
    store.status = `Decision not recorded: ${messageOf(err)}`;
    return false;
  }
}

/** Says that a link still holds, now that its target has been read again.
 * `target` is what was shown to the reader. */
export async function acceptLink(item: ItemDto, link: LinkDto, target: ItemFullDto): Promise<boolean> {
  if (unsaved(item.id)) {
    store.status = `Save your edits of ${item.id} before you accept its links`;
    return false;
  }
  const { rel, to } = link;
  const project = store.projectId;
  try {
    await api.acceptLink({ item: item.id, actor: "local", rel, to, seen: target.content });
  } catch (err) {
    store.status = `Link not accepted: ${messageOf(err)}`;
    return false;
  }
  store.status = `${item.id}: ${rel} ${to} accepted`;
  // The new revision comes with the content it has. Without an answer the former
  // one stays, and the server refuses what is based on it.
  const read = await api.item(item.id).catch(() => null);
  if (read && project === store.projectId && !unsaved(item.id)) show(read);
  return true;
}

/** Immediate local mirror: the edit is visible in ALL views
 * (grid `store.items` AND the items of both documents' sections). */
export function applyLocal(id: string, field: string, value: string): void {
  if (field === "body_md") store.bodies[id] = value;
  for (const item of copies(id)) (item as unknown as Record<string, string>)[field] = value;
}

/** Local mirror of links (Document ↔ Grid, two panels). */
export function applyLocalLink(id: string, links: LinkDto[]): void {
  for (const item of copies(id)) item.links = links;
}

/** Local mirror of attributes; `undefined` removes one. */
export function applyLocalAttr(id: string, patch: Record<string, string | undefined>): void {
  for (const item of copies(id)) {
    const merged = { ...(item.attrs ?? {}), ...patch };
    item.attrs = Object.fromEntries(
      Object.entries(merged).filter((e): e is [string, string] => e[1] !== undefined),
    );
  }
}

/** Reordering: exchanges a card with its neighbour (up / down). The server
 * sorts a section by `attrs.ord`, the items without one last: every card down
 * to the moved ones gets its number, or the others would fall behind. */
export function moveItem(id: string, dir: -1 | 1): void {
  for (const sec of loadedDocs().flatMap((d) => d.sections)) {
    const idx = sec.items.findIndex((i) => i.id === id);
    const a = sec.items[idx];
    const b = sec.items[idx + dir];
    if (!a || !b) continue;
    const last = Math.max(idx, idx + dir);
    const next = [...sec.items];
    next.splice(idx, 1, b);
    next.splice(idx + dir, 1, a);
    const numbered = next.filter((i, n) => n <= last || i.attrs?.ord !== undefined);
    if (!numbered.every((i) => editable(i.id))) return;
    numbered.forEach((i, n) => {
      const ord = String(n + 1);
      if (i.attrs?.ord !== ord) pushAttr(i.id, { ord });
    });
    orderSections();
    return;
  }
}

/** Order of the cards while a reordering waits: the server only sorts them
 * once it is saved. */
function orderSections(): void {
  const moved = new Set(store.pendingAttrs.filter((p) => "ord" in p.attrs).map((p) => p.id));
  const rank = (i: ItemDto): number => {
    const ord = i.attrs?.ord?.trim() ?? "";
    return /^\d+$/.test(ord) ? Number(ord) : Number.POSITIVE_INFINITY;
  };
  for (const sec of loadedDocs().flatMap((d) => d.sections)) {
    if (!sec.items.some((i) => moved.has(i.id))) continue;
    sec.items = [...sec.items].sort((x, y) => (rank(x) === rank(y) ? 0 : rank(x) - rank(y)));
  }
}

/** v0.1.6 — In-place section renaming: the `section` field queued in
 * PENDING for ALL the section's items (one Ctrl+S persists everything), in
 * the document where it was asked and nowhere else. */
export function pushSectionRename(section: string, name: string, docId: string = store.docId): void {
  const doc = loadedDocs().find((d) => d.id === docId);
  const items = (doc?.sections ?? []).filter((s) => s.name === section).flatMap((s) => s.items);
  for (const it of items) if (!it.readonly) editField(it.id, "section", name);
}

/** Shows the waiting edits again over what was just loaded: whole items, or
 * their statements alone. */
function applyPending(fresh: Map<string, ItemDto>, bodiesOnly = false): void {
  // What was just read replaces what was remembered; a grid row comes
  // without its statement, which then stays as remembered.
  const read = (id: string, name: string): boolean =>
    name === "body_md" ? fresh.get(id)?.body_md !== undefined : !bodiesOnly && fresh.has(id);
  for (const [key, o] of originals) if (read(o.id, o.name)) originals.delete(key);
  const put = (id: string, name: string, value: unknown): void => {
    if (read(id, name)) originals.set(`${id}\n${name}`, { id, name, value });
  };
  for (const e of store.pending) {
    const item = fresh.get(e.id) as Record<string, unknown> | undefined;
    put(e.id, e.field, String(item?.[e.field] ?? ""));
    applyLocal(e.id, e.field, e.value);
  }
  store.pendingLinks = store.pendingLinks.map(toRaw).map((p) => {
    const item = bodiesOnly ? undefined : fresh.get(p.id);
    return item ? rebased(p, item) : p;
  });
  for (const p of store.pendingLinks) {
    put(p.id, "links", fresh.get(p.id)?.links ?? []);
    applyLocalLink(p.id, p.links);
  }
  for (const p of store.pendingAttrs) {
    for (const key of Object.keys(p.attrs)) put(p.id, `attr:${key}`, fresh.get(p.id)?.attrs?.[key]);
    applyLocalAttr(p.id, p.attrs);
  }
  orderSections();
}

/** What one PATCH carries: the edits of an item made on the same revision. */
interface Batch {
  id: string;
  base: number;
  edits: PendingEdit[];
  links: PendingLink | null;
  attrs: Record<string, string> | null;
}

/** The batch that was sent and not answered yet. */
let inFlight: Batch | null = null;

/** Coalescing: one PATCH per item and revision, fields merged. */
function batches(): Batch[] {
  const out = new Map<string, Batch>();
  const of = (id: string, base: number): Batch => {
    const key = `${id}\n${base}`;
    const batch = out.get(key) ?? { id, base, edits: [], links: null, attrs: null };
    out.set(key, batch);
    return batch;
  };
  for (const e of store.pending.map(toRaw)) of(e.id, e.baseRevision).edits.push(e);
  for (const p of store.pendingLinks.map(toRaw)) of(p.id, p.baseRevision).links = p;
  for (const p of store.pendingAttrs.map(toRaw)) {
    const batch = of(p.id, p.baseRevision);
    batch.attrs = { ...batch.attrs, ...p.attrs };
  }
  return [...out.values()];
}

/** Edits of the queue by item, the last value of each field. */
export function coalesce(): Map<string, { base: number; fields: Record<string, string> }> {
  const byId = new Map<string, { base: number; fields: Record<string, string> }>();
  for (const e of store.pending) {
    const cur = byId.get(e.id) ?? { base: e.baseRevision, fields: {} };
    cur.fields[e.field] = e.value;
    byId.set(e.id, cur);
  }
  return byId;
}

/** Takes out of the queue what the server accepted, and only that: a refused
 * field stays with its reason, a value typed during the save stays on the
 * revision that the save produced. `revision` is null when all is refused. */
function settle(batch: Batch, revision: number | null, conflicts: PatchConflictDto[]): void {
  const { id } = batch;
  const refused = new Map(conflicts.map((c) => [c.field, reason(c)]));
  const held = new Map(conflicts.map((c) => [c.field, c.current]));
  const accepted = (name: string): boolean => revision !== null && !refused.has(name);
  const onServer = (name: string, value: unknown): void => {
    if (accepted(name)) originals.set(`${id}\n${name}`, { id, name, value });
  };

  store.pending = store.pending.map(toRaw).flatMap((e) => {
    const sent = batch.edits.find((s) => s.id === e.id && s.field === e.field);
    if (!sent) return [e];
    const name = e.field === "body_md" ? "body" : e.field;
    onServer(name === "body" ? "body_md" : name, sent.value);
    if (!accepted(name)) {
      if (e === sent) return [{ ...e, refused: refused.get(name) ?? "refused" }];
      // Typed back meanwhile to the value that the server says it holds. The
      // one read before the save may have been replaced by someone else.
      return held.get(name) === e.value ? [] : [e];
    }
    return e === sent ? [] : [{ ...e, baseRevision: revision ?? e.baseRevision }];
  });

  store.pendingLinks = store.pendingLinks.map(toRaw).flatMap((p) => {
    const sent = batch.links;
    if (!sent || p.id !== id) return [p];
    onServer("links", sent.links);
    if (!accepted("links")) return [p === sent ? { ...p, refused: refused.get("links") ?? "refused" } : p];
    if (p === sent) return [];
    // What was saved is no longer an edit, unless it was touched again: it now
    // follows the server. A later state of it may have been read meanwhile.
    const touched = p.touched.filter((l) => !sent.touched.includes(l));
    return [{ ...p, touched, baseRevision: Math.max(revision ?? 0, p.baseRevision) }];
  });

  setAttrEdits(
    attrEdits().flatMap((e): AttrEdit[] => {
      const sent = e.id === id ? batch.attrs?.[e.key] : undefined;
      if (sent === undefined) return [e];
      const name = `attr:${e.key}`;
      onServer(name, sent);
      if (!accepted(name)) return [e.value === sent ? { ...e, refused: refused.get(name) ?? "refused" } : e];
      return e.value === sent ? [] : [{ ...e, base: revision ?? e.base, refused: undefined }];
    }),
  );

  // The statement on screen is that of the new revision, if it was sent, or if
  // nobody else wrote in between.
  const known = store.bodyRevs[id];
  const sentBody = batch.edits.some((e) => e.field === "body_md") && accepted("body");
  if (revision !== null && known !== undefined && (sentBody || (known === batch.base && revision === known + 1))) {
    store.bodyRevs[id] = revision;
    ahead.set(id, ++saves);
  }
  if (revision !== null) written++;
  prune();
}

function reason(c: PatchConflictDto): string {
  return c.reason ?? `changed by someone else in revision ${c.changed_at_revision ?? "?"}`;
}

const messageOf = (err: unknown): string => (err instanceof Error ? err.message : String(err));

/** Changes when the queue is emptied: a save under way then stops. */
let queueRun = 0;
let running: Promise<boolean> | null = null;

/** Sending the queue (Ctrl+S / button). Resolves to true when nothing is left
 * to save; whatever was not accepted stays in PENDING (zero-loss rule). */
export function saveNow(): Promise<boolean> {
  if (running) return running;
  if (pendingTotal() === 0) return Promise.resolve(true);
  store.saving = true;
  running = drain().finally(() => {
    running = null;
    store.saving = false;
  });
  return running;
}

async function drain(): Promise<boolean> {
  const run = queueRun;
  let saved = 0;
  let refusals = 0;
  let failure = "";
  const kept: string[] = [];
  for (const batch of batches()) {
    if (run !== queueRun) return false; // discarded meanwhile
    const size = batch.edits.length + (batch.links ? 1 : 0) + (batch.attrs ? 1 : 0);
    const names = [
      ...batch.edits.map((e) => (e.field === "body_md" ? "body" : e.field)),
      ...(batch.links ? ["links"] : []),
      ...Object.keys(batch.attrs ?? {}).map((k) => `attr:${k}`),
    ];
    let conflicts: PatchConflictDto[];
    let revision: number | null = null;
    inFlight = batch;
    try {
      // ONE PATCH per item: scalars + links + attributes merged.
      const out = await api.patch(batch.id, {
        actor: "local",
        base_revision: batch.base,
        ...Object.fromEntries(batch.edits.map((e) => [e.field, e.value])),
        ...(batch.links ? { links: batch.links.links } : {}),
        ...(batch.attrs ? { attrs: batch.attrs } : {}),
      });
      conflicts = out.conflicts ?? [];
      revision = out.revision ?? batch.base + 1;
    } catch (err) {
      if (!(err instanceof HttpError)) {
        // The server cannot be reached: the rest waits as it is.
        failure = messageOf(err);
        break;
      }
      if (err.status === 401) {
        // The session ended: nothing is refused, the same person signs in again.
        failure = "sign in again, then save";
        break;
      }
      const why = err.message;
      conflicts = err.conflicts.length ? err.conflicts : names.map((field) => ({ field, reason: why }));
    } finally {
      inFlight = null;
    }
    if (run !== queueRun) return false;
    const refused = new Map(conflicts.map((c) => [c.field, reason(c)]));
    settle(batch, revision, conflicts);
    if (revision !== null) saved += size;
    refusals += refused.size;
    for (const [field, why] of refused) kept.push(`${batch.id} ${field}: ${why}`);
  }
  if (saved > 0 || refusals > 0) {
    // The revisions have moved: the views follow, waiting edits on top.
    await reload().catch((err: unknown) => {
      failure ||= `saved, but the document could not be reloaded: ${messageOf(err)}`;
    });
    if (run !== queueRun) return false;
  }
  if (failure) store.status = `Failed: ${failure} — edits kept`;
  else if (kept.length) store.status = `Not saved, edits kept — ${kept.join(" · ")}`;
  else store.status = `Saved: ${saved} edit(s)`;
  return pendingTotal() === 0;
}

function pendingTotal(): number {
  return store.pending.length + store.pendingLinks.length + store.pendingAttrs.length;
}

/** Empties the queue and shows again what the server holds. */
export function cancelPending(): void {
  const project = routing.projectId;
  const again = async (): Promise<void> => {
    if (project === routing.projectId) await reload();
  };
  const reordered = discard();
  // A request that is already sent may still be accepted: the views then show
  // what it wrote.
  if (running) void running.then(again).catch(() => undefined);
  else if (reordered) void again().catch(() => undefined);
}

/** Empties the queue. Returns whether a reordering was waiting. */
function discard(): boolean {
  const n = pendingTotal();
  const reordered = store.pendingAttrs.some((p) => "ord" in p.attrs);
  queueRun++;
  inFlight = null;
  store.pending = [];
  store.pendingLinks = [];
  store.pendingAttrs = [];
  for (const { id, name, value } of originals.values()) {
    if (name === "links") applyLocalLink(id, value as LinkDto[]);
    else if (name.startsWith("attr:")) applyLocalAttr(id, { [name.slice(5)]: value as string | undefined });
    else applyLocal(id, name, String(value ?? ""));
  }
  originals.clear();
  store.status = `Edits discarded (${n})`;
  return reordered;
}

/** Forgets the waiting edits of an item that is no longer there. */
function forget(id: string): void {
  store.pending = store.pending.filter((e) => e.id !== id);
  store.pendingLinks = store.pendingLinks.filter((p) => p.id !== id);
  store.pendingAttrs = store.pendingAttrs.filter((p) => p.id !== id);
}

/** Items whose row still shows the revision from before a save, with the number
 * of that save, until rows that were asked for later arrive. */
const ahead = new Map<string, number>();
let saves = 0;
/** Edits that the server accepted: what was asked for before one may be older. */
let written = 0;

/** Statements in the cache that the cards and the grid read. One that is older
 * than the statement on screen is left out, unless its item did go back to that
 * revision. Returns the items, without the statements left out. */
function cacheBodies(items: ItemDto[]): ItemDto[] {
  const bodies = { ...store.bodies };
  const revs = { ...store.bodyRevs };
  const rows = new Map(store.items.map((i) => [i.id, i.revision]));
  const out = items.map((it) => {
    if (it.body_md === undefined) return { ...it };
    const known = it.id in bodies ? revs[it.id] : undefined;
    if (known !== undefined && it.revision < known && (ahead.has(it.id) || it.revision !== rows.get(it.id))) {
      const { body_md: _older, ...rest } = it;
      return rest;
    }
    bodies[it.id] = it.body_md;
    revs[it.id] = it.revision;
    return { ...it };
  });
  store.bodies = bodies;
  store.bodyRevs = revs;
  return out;
}

/** Whether the statement of a row is missing, or older than the row. */
export function staleBody(row: ItemDto): boolean {
  return store.bodies[row.id] === undefined || (store.bodyRevs[row.id] ?? row.revision) < row.revision;
}

/** Puts rows that were just read among the loaded ones, in place of their
 * former state. The others stay only if they are still of use. */
function placeRows(fresh: ItemDto[], stays: (row: ItemDto) => boolean): void {
  const byId = new Map(fresh.map((i) => [i.id, i]));
  store.items = [...byId.values(), ...store.items.filter((i) => !byId.has(i.id) && stays(i))];
  store.uidmap = { ...store.uidmap, ...Object.fromEntries(fresh.filter((i) => i.uid).map((i) => [i.id, i.uid])) };
}

/** Whether a row belongs to an open document, or is selected. */
function inUse(row: ItemDto): boolean {
  return (
    row.id === store.selectedId ||
    row.id === store.split.selectedId ||
    docHolds(store.docId, row) ||
    (store.split.open && docHolds(store.split.docId, row))
  );
}

/** Whether a grid of all items is on screen. */
function listsAll(): boolean {
  return store.gridScope === "all" && (store.view === "grid" || (store.split.open && store.split.view === "grid"));
}

let listRun = 0;
/** The filters of the rows that are listed, and the last of these rows. */
let listed = { of: "", last: "" };

const listFilters = (): string => JSON.stringify([routing.projectId, store.kindFilter, store.statusFilter]);

function setListed(of: string, items: ItemDto[], loaded: number, total: number): void {
  store.listed = { total, loaded };
  listed = { of, last: items[items.length - 1]?.id ?? "" };
}

/** Rows of the grid of all items from `from` on, `upTo` in all at least. */
async function readList(from: number, upTo: number): Promise<{ items: ItemDto[]; total: number }> {
  const filters = { kind: store.kindFilter, status: store.statusFilter, bodies: true };
  const items: ItemDto[] = [];
  for (;;) {
    const page = await api.items({ ...filters, offset: from + items.length });
    items.push(...page.items);
    const total = page.total ?? items.length;
    const read = from + items.length;
    if (!page.items.length || read >= Math.min(total, upTo)) return { items, total };
  }
}

/** Grid of all items: its first rows, or the next ones. The server filters
 * them, and the rest of the project stays where it is. */
export async function loadRows(next = false): Promise<void> {
  const run = ++listRun;
  const before = written;
  const of = listFilters();
  // The rows of other filters have no next ones here.
  const loaded = next && listed.of === of ? store.listed.loaded : 0;
  // After a save, the reload that follows it reads these rows again.
  const current = (): boolean => run === listRun && before === written && of === listFilters();
  try {
    // The last row is read again: elsewhere it may have moved, with those that
    // follow it.
    let from = Math.max(0, loaded - 1);
    let { items, total } = await readList(from, loaded + 1);
    if (from && current() && (total !== store.listed.total || items[0]?.id !== listed.last)) {
      from = 0;
      ({ items, total } = await readList(0, loaded + 1));
    }
    if (!current()) return;
    const goesOn = from > 0;
    setListed(of, items, from + items.length, total);
    placeRows(items, (row) => goesOn || inUse(row));
    applyPending(new Map(cacheBodies(items).map((i) => [i.id, i])));
  } catch (err) {
    if (current()) throw err;
  }
}

/** An item that may not be loaded yet: a link or a search leads anywhere. */
async function loadItem(id: string): Promise<ItemDto | null> {
  const loaded = (): ItemDto | null => store.items.find((i) => i.id === id) ?? null;
  const row = loaded();
  if (row) return row;
  const project = routing.projectId;
  let item: ItemFullDto | null;
  let before: number;
  do {
    before = written;
    item = await api.item(id).catch((err: unknown) => {
      store.status = `Cannot open ${id}: ${messageOf(err)}`;
      return null;
    });
    // What was read may be from before a save that ended meanwhile.
  } while (item && before !== written && project === routing.projectId);
  if (!item || project !== routing.projectId) return null;
  if (!loaded()) {
    placeRows([item], () => true);
    applyPending(new Map(cacheBodies([item]).map((i) => [i.id, i])));
  }
  return loaded();
}

/** Items that must stay loaded although no open document holds them: the
 * selected ones, and those whose edits were refused, to edit them again on what
 * the server now holds. */
function kept(): Set<string> {
  const refused = [...store.pending, ...store.pendingLinks, ...store.pendingAttrs].filter((e) => e.refused);
  const ids = [store.selectedId, store.split.selectedId, ...refused.map((e) => e.id)];
  return new Set(ids.filter((id): id is string => !!id));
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
  const project = routing.projectId;
  const t = await api.doctree().catch(() => null);
  // Without an answer the tree on screen stays: showing an empty one would
  // make the next filing save it as such.
  if (!t || project !== routing.projectId) return;
  store.doctree = { nodes: (t.nodes ?? []).map(normalizeNode) };
}

/** Documents of a workspace shown at first in the sidebar. */
export const DOCS_SHOWN = 200;

/** All paths of the tree (the documents' selector):
 * `System`, `System / Tests`, ... */
export const doctreePaths = computed(() => {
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
});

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

/** Whether the tree is too large to be shown unfolded. */
export const largeTree = computed(() => allNodeDocs().size > DOCS_SHOWN);

/** Whether a workspace holds a document, all levels included. */
export function nodeHolds(node: DoctreeNode, docId: string): boolean {
  return node.docs.includes(docId) || node.children.some((n) => nodeHolds(n, docId));
}

export function findNode(id: string, ns: DoctreeNode[] = store.doctree.nodes): DoctreeNode | null {
  for (const n of ns) {
    if (n.id === id) return n;
    const hit = findNode(id, n.children);
    if (hit) return hit;
  }
  return null;
}

/** Persisting the tree (PUT /api/doctree) then reloading. Returns whether it
 * was saved; when it was not, the status says why. */
export async function saveDoctree(): Promise<boolean> {
  let failure = "";
  try {
    await api.putDoctree({ nodes: store.doctree.nodes });
  } catch (err) {
    failure = messageOf(err);
  }
  await loadDoctree();
  if (failure) store.status = `Workspaces not saved: ${failure}`;
  return !failure;
}

/** New workspace: under `parentId`, or at the root when empty. */
export async function addWorkspaceNode(parentId: string, name: string): Promise<boolean> {
  const node: DoctreeNode = {
    id: `ws-${Date.now().toString(36)}-${Math.floor(Math.random() * 1e6).toString(36)}`,
    name,
    docs: [],
    children: [],
  };
  const parent = parentId ? findNode(parentId) : null;
  if (parent) parent.children = [...parent.children, node];
  else store.doctree.nodes = [...store.doctree.nodes, node];
  return saveDoctree();
}

/** Moves a document into a workspace (id) or "Unclassified" (""). */
export async function moveDocToNode(docId: string, targetId: string): Promise<boolean> {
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
  return saveDoctree();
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
  if (await saveDoctree()) {
    store.status = "Workspace removed — documents and sub-workspaces moved up (nothing is lost)";
  }
}

/** v0.1.8 — opens a document (sidebar, palette...) and remembers the last
 * one opened (restored at boot, stable F5). */
export async function openDoc(id: string): Promise<void> {
  if (store.compare && store.compare.docId !== id) exitCompare();
  store.docId = id;
  store.selectedId = null;
  store.folio = 0;
  await refreshDoc().catch((err: unknown) => {
    store.status = `Cannot open ${id}: ${messageOf(err)}`;
  });
}

/** Opens a document in the secondary panel. */
export async function openSplitDoc(id: string): Promise<void> {
  store.split.docId = id;
  store.split.selectedId = null;
  store.split.folio = 0;
  await refreshSplit().catch((err: unknown) => {
    store.status = `Cannot open ${id}: ${messageOf(err)}`;
  });
}

/** Whether a document holds an item: the item names it, in any case, or names
 * none and is of a kind that the document collects (same rule as the server). */
export function docHolds(docId: string, item: ItemDto): boolean {
  if (item.doc) return item.doc.toLowerCase() === docId.toLowerCase();
  return store.boot?.docs.find((d) => d.id === docId)?.kinds?.includes(item.kind) ?? false;
}

let selectRun = 0;
/** What is open and selected: an item that was asked for gives way to what was
 * chosen since then, in any panel. */
const place = (): string => JSON.stringify([routing.projectId, store.docId, store.selectedId]);

/** Selects an item, wherever it is in the project. */
export async function selectItem(id: string): Promise<void> {
  const run = ++selectRun;
  const from = place();
  if ((await loadItem(id)) && run === selectRun && from === place()) store.selectedId = id;
}

/** Shows an item in the document that holds it. */
export async function openItem(id: string): Promise<void> {
  const run = ++selectRun;
  let from = place();
  const current = (): boolean => run === selectRun && from === place();
  const item = await loadItem(id);
  if (!item || !current()) return;
  if (!docHolds(store.docId, item)) {
    const doc = store.boot?.docs.find((d) => !d.synthetic && docHolds(d.id, item));
    if (doc) {
      const opening = openDoc(doc.id);
      from = place();
      await opening;
    }
    // Obsolete, or of no document: the document did not bring it.
    if (!current() || !(await loadItem(id)) || !current()) return;
  }
  store.selectedId = id;
  store.reveal = { id };
  store.status = `Selection: ${id}`;
}

const titles = computed(() => new Map(store.boot?.docs.map((d) => [d.id, d.title])));

/** Title of a document (its id when it has none). */
export function docTitle(id: string): string {
  return titles.value.get(id) ?? id;
}

/** v0.1.7 — enables the inline compare mode (baseline -> worktree). */
export async function loadCompare(from: string): Promise<void> {
  const docId = store.docId;
  const project = routing.projectId;
  const data = await api.redlineJson(docId, from, "worktree");
  if (docId !== store.docId || project !== routing.projectId) return;
  store.compare = { docId, from, to: "worktree", data, baselineView: false };
}

/** Exits the compare mode. */
export function exitCompare(): void {
  store.compare = null;
}

// An answer is shown only if it is still the one that was asked last, for the
// document and the project on screen.
let mainRun = 0;
let splitRun = 0;
/** Reloads of each panel that were shown: they share their rows, and the other
 * panel reads again what it had read before. */
let mainShown = 0;
let splitShown = 0;

/** Loading / reloading of the main document (after Ctrl+S, nav), with the
 * rows of the grid, so the base revisions stay correct from one save to the
 * next. The waiting edits are shown over what was loaded. */
export async function refreshDoc(): Promise<void> {
  const docId = store.docId;
  if (!docId) return;
  const run = ++mainRun;
  const project = routing.projectId;
  // v0.1.8 — the current document survives an F5 (stable grid).
  try {
    localStorage.setItem(DOC_KEY, docId);
  } catch {
    /* storage unavailable: fall back to the first document */
  }
  const before = saves;
  const current = (): boolean => run === mainRun && docId === store.docId && project === routing.projectId;
  const listing = ++listRun;
  const filters = listFilters();
  const splitBefore = splitShown;
  const [doc, own, list] = await Promise.all([
    api.docView(docId),
    api.docItems(docId),
    listsAll() ? readList(0, store.listed.loaded) : null,
  ]);
  if (!current()) return;
  const read = new Set([...(list?.items ?? []), ...own].map((i) => i.id));
  const missing = [...kept()].filter((id) => !read.has(id));
  // One that is gone is no longer shown; without an answer, its row stays.
  const gone = new Set<string>();
  const found = await Promise.all(
    missing.map((id) =>
      api.item(id).catch((err: unknown) => {
        if (err instanceof HttpError && err.status === 404) gone.add(id);
        return null;
      }),
    ),
  );
  if (!current()) return;
  if (splitBefore !== splitShown) return refreshDoc();
  mainShown++;
  const extra = found.filter((i): i is ItemFullDto => i !== null);
  // A list read meanwhile, for other filters, stays instead.
  const others = listing === listRun ? list : null;
  const rows = [...(others?.items ?? []), ...own];
  for (const [id, save] of ahead) if (save <= before) ahead.delete(id);
  store.doc = doc;
  if (others) setListed(filters, others.items, others.items.length, others.total);
  const chosen = kept();
  const besides = (row: ItemDto): boolean =>
    (chosen.has(row.id) && !gone.has(row.id)) || (store.split.open && docHolds(store.split.docId, row));
  placeRows([...extra, ...rows], (row) => besides(row) || (!others && listsAll() && !docHolds(docId, row)));
  const cards = doc.sections.flatMap((s) => s.items);
  applyPending(new Map([...own.map((i) => ({ ...i })), ...cacheBodies([...extra, ...(others?.items ?? []), ...cards])].map((i) => [i.id, i])));
}

/** Loading / reloading of the secondary panel's document (split). */
export async function refreshSplit(): Promise<void> {
  const docId = store.split.docId;
  if (!docId) return;
  const run = ++splitRun;
  const project = routing.projectId;
  const mainBefore = mainShown;
  const [doc, own] = await Promise.all([api.docView(docId), api.docItems(docId)]);
  if (run !== splitRun || docId !== store.split.docId || project !== routing.projectId) return;
  if (mainBefore !== mainShown) return refreshSplit();
  splitShown++;
  store.split.doc = doc;
  placeRows(own, (row) => !docHolds(docId, row));
  const cards = cacheBodies(doc.sections.flatMap((s) => s.items));
  applyPending(new Map([...own.map((i) => ({ ...i })), ...cards].map((i) => [i.id, i])));
}

/** Both panels. */
async function reload(): Promise<void> {
  await refreshDoc();
  if (store.split.open) await refreshSplit();
}

/** Full store reload WITHOUT a page reload (after an Excel import:
 * bootstrap, current document, grid mirror, split). */
export async function refreshAll(): Promise<void> {
  store.boot = await api.bootstrap();
  // A document that went to the trash is no longer open.
  const known = (id: string): boolean => !!store.boot?.docs.some((d) => d.id === id);
  if (!known(store.docId)) store.docId = store.boot.docs[0]?.id ?? "";
  if (!known(store.split.docId)) store.split.docId = store.docId;
  await reload();
  await loadLinkRels();
  await loadDoctree();
}

/** Relations that a link can have. The last ones stay when they cannot be read. */
async function loadLinkRels(): Promise<void> {
  const project = routing.projectId;
  const rels = await api.linkrels().catch(() => null);
  if (rels && project === routing.projectId) store.linkRels = rels.rows;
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
    store.split.open = true;
    void openSplitDoc(store.split.docId);
    store.status = "Two documents side by side";
  } else {
    store.split.open = false;
    store.split.doc = null;
    if (store.savedSides) {
      store.leftOpen = store.savedSides.left;
      store.rightOpen = store.savedSides.right;
      store.savedSides = null;
    }
    store.status = "Second document closed";
  }
}

/** Bootstrapping: bootstrap + first document + link vocabulary. */
const PROJECT_KEY = "tessagraph.projectId";

/** v0.1.11 — a failing boot (fetch aborted twice on wedged sockets) must
 * never leave the UI stuck in `status:""` with no way out: an automatic
 * retry (replays on a healthy socket proved they repair the wedge), then
 * an honest error status if it persists. */
export async function boot(forceProject?: string): Promise<void> {
  const run = ++bootRun;
  try {
    await bootInner(run, forceProject);
  } catch (err1) {
    if (run !== bootRun) return;
    store.status = "Reloading…";
    try {
      await bootInner(run, forceProject);
    } catch {
      if (run === bootRun) store.status = `Loading error: ${String(err1).slice(0, 80)}`;
    }
  }
}

/** The last start wins: a project chosen while another one loads. */
let bootRun = 0;

async function bootInner(run: number, forceProject?: string): Promise<void> {
  // v0.1.11 — project list (unscoped) + persisted selection; all following
  // requests go under /api/p/<projectId>/....
  store.status = "";
  const prj = await loadProjects();
  if (run !== bootRun) return;
  // Signed in, but nobody has opened a project to this person yet.
  if (prj.projects.length === 0) {
    store.projectId = routing.projectId = "";
    store.boot = null;
    store.status = "No project";
    return;
  }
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
  const info = await api.bootstrap();
  if (run !== bootRun) return;
  store.boot = info;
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
  await refreshDoc();
  const rels = (await api.linkrels().catch(() => null))?.rows ?? [];
  await loadDoctree();
  if (run !== bootRun) return;
  store.linkRels = rels;
  store.status = "Ready";
}

/** Projects of the server, for the selector. */
export async function loadProjects(): Promise<ProjectsDto> {
  const prj = await api.projects();
  store.projects = prj.projects;
  store.multiProjectMode = prj.multi_project_mode;
  return prj;
}

/** From the least to the most: each includes the previous ones. */
export const ROLES: Role[] = ["reader", "author", "reviewer", "admin"];

/** The person has at least this role in the current project. Without accounts,
 * everything is allowed. The server checks it again: this only spares people
 * the buttons that it would refuse. */
export function can(role: Role): boolean {
  const mine = store.projects.find((p) => p.id === store.projectId)?.role;
  return mine === undefined || ROLES.indexOf(mine) >= ROLES.indexOf(role);
}

/** Someone who has something to administer: this project, or the server. */
export const administers = (): boolean => !!session.user?.server_admin || (store.projectId !== "" && can("admin"));

export function openAdmin(page = "general"): void {
  store.adminPage = page;
  store.adminOpen = true;
}

/** v0.1.11 — synthetic document (e.g. TRC): read-only on the UI side. */
export const docSynthetic = computed(
  () => !!store.boot?.docs.find((d) => d.id === store.docId)?.synthetic,
);

/** A document is on screen, in one of its views (or the list of all items). */
export const inDocument = computed(() => store.view !== "home" && store.view !== "trace");

/** Every item, whatever its document, narrowed to a type or a status. */
export function showItems(kind = "", status = ""): void {
  store.kindFilter = kind;
  store.statusFilter = status;
  store.gridScope = "all";
  store.view = "grid";
}

/** Counts of the project: the changes of the others show in them too. */
export async function refreshCounts(): Promise<void> {
  const project = routing.projectId;
  const info = await api.bootstrap().catch(() => null);
  if (info && project === routing.projectId) store.boot = info;
}

/** Goes to an item in its document, and brings it into sight. */
export async function goToItem(id: string): Promise<void> {
  store.view = "document";
  await openItem(id);
}

/** The document view shows a past state: nothing of it can be edited. */
export const pastState = computed(
  () => store.view === "document" && store.compare?.docId === store.docId && store.compare.baselineView,
);

/** v0.1.11 — project switch with a PENDING guard (never a silent
 * loss): non-empty queue -> modal (save / discard / stay). */
export function switchProject(id: string): void {
  if (id === store.projectId || !id) return;
  if (pendingTotal() > 0 || running) {
    store.projectGuard = { target: id };
    return;
  }
  void doSwitchProject(id);
}

/** Effective switch: resets PENDING/split/compare, full scoped re-boot.
 * Nothing of the former project stays, neither edits nor clipboard. */
export async function doSwitchProject(id: string): Promise<void> {
  discard();
  store.projectGuard = null;
  // The request under way still belongs to the former project.
  switchingTo = id;
  await running?.catch(() => false);
  if (switchingTo !== id) return; // another project was chosen meanwhile
  store.split.open = false;
  store.split.doc = null;
  store.compare = null;
  store.view = "document";
  store.docId = "";
  store.selectedId = null;
  store.doc = null;
  store.items = [];
  store.listed = { total: 0, loaded: 0 };
  listRun++;
  store.bodies = {};
  store.bodyRevs = {};
  ahead.clear();
  store.uidmap = {};
  store.doctree = { nodes: [] };
  clipboard.value = null;
  store.projectId = id;
  routing.projectId = id;
  switchingTo = null;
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
  () => pendingTotal(),
);

// ===== v0.1.20 — item clipboard + trash =====
export const clipboard = ref<{ id: string } | null>(null);

export async function copyItem(id: string): Promise<void> {
  clipboard.value = { id };
  store.status = `${id} copied — "Paste" will duplicate it`;
}

export async function trashItem(id: string): Promise<void> {
  const project = routing.projectId;
  try {
    await api.trashMove("item", id);
  } catch (err) {
    store.status = `Cannot move ${id} to trash: ${messageOf(err)}`;
    return;
  }
  if (project !== routing.projectId) return;
  forget(id);
  await refreshAll();
  store.status = `${id} moved to trash (restorable)`;
}

export async function restoreFromTrash(kind: "item" | "doc", id: string): Promise<void> {
  await api.trashRestore(kind, id);
  await refreshAll();
  store.status = `${id} restored`;
}

export async function pasteItem(): Promise<void> {
  const c = clipboard.value;
  if (!c) {
    store.status = "Clipboard empty";
    return;
  }
  const project = routing.projectId;
  try {
    const nid = await api.duplicateItem(c.id);
    if (project !== routing.projectId) return;
    await refreshAll();
    await selectItem(nid);
    store.status = `Pasted from ${c.id} -> ${nid}`;
  } catch (err) {
    store.status = `Cannot paste: ${messageOf(err)}`;
  }
}

/** v0.1.20 — trash a document (restorable from the sidebar). */
export async function trashDoc(id: string): Promise<void> {
  try {
    await api.trashMove("doc", id);
  } catch (err) {
    store.status = `Cannot move ${id} to trash: ${messageOf(err)}`;
    return;
  }
  await refreshAll();
  store.status = `${id} moved to trash (restorable)`;
}
