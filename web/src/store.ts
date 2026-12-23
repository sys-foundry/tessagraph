/**
 * Store réactif unique — TOUT l'état de l'interface vit ici (un `reactive`),
 * et toute mutation passe par la file PENDING vidée par `Ctrl+S` : aucun
 * PATCH au blur, jamais. Le miroir local (Document ↔ Grille) est immédiat.
 * v0.1.5 — Split View, liens, attributs (rationale/ord/revue), filtre kind.
 * v0.1.6 — cache partagé `bodies` (corps réels de la grille), `uidmap`
 * (UIDs composés), `doctree` (arborescence Oxynote), renommage de section.
 */
import { reactive, computed } from "vue";
import { api, routing, type PendingEdit, type ItemDto, type DocView, type BootstrapDto, type LinkDto, type LinkRelDto, type CompareDto, type CompareField, type CompareSegment } from "./api";

/** v0.1.8 — dernier document ouvert, restauré au boot : un F5 (typique
 * après un classement de document) ne change plus de document courant. */
const DOC_KEY = "tessagraph.docId";

export type ViewName = "document" | "grid" | "diagram";

/** État du panneau secondaire du Split View. */
export interface SplitState {
  open: boolean;
  docId: string;
  view: ViewName;
  selectedId: string | null;
  doc: DocView | null;
  folio: number;
}

/** Lien en attente : la liste COMPLÈTE des liens de l'objet (le PATCH
 * serveur remplace la liste), empilée dans la file PENDING (Ctrl+S). */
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

/** v0.1.8 — workspace imbriqué de l'arborescence (GET/PUT /api/doctree) :
 * arbre récursif — les documents (`docs`) et sous-espaces (`children`)
 * vivent sous leur espace ; le classement est purement organisationnel et
 * ne perd jamais de document. */
export interface DoctreeNode {
  id: string;
  name: string;
  docs: string[];
  children: DoctreeNode[];
}

/** v0.1.7 — mode Comparaison inline (redline JSON) dans la Vue Document. */
export interface CompareState {
  from: string;
  to: string;
  data: CompareDto | null;
  baselineView: boolean;
}

/** v0.1.7 — état de diff d'une carte (Vue Document en mode comparaison). */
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
  items: ItemDto[]; // miroir grille (mêmes objets que le document)
  bodies: Record<string, string>; // v0.1.6 : corps réels (statement grille + cartes)
  uidmap: Record<string, string>; // v0.1.6 : id → UID composé (type-contexte-numéro)
  doctree: { nodes: DoctreeNode[] }; // v0.1.8 : workspaces imbriqués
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
  /** v0.1.7 — périmètre de la Vue Grille : document courant ou tout. */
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

/** Miroir local : l'objet sélectionné du panneau principal, toutes vues. */
export const selectedItem = computed<ItemDto | null>(
  () => store.items.find((i) => i.id === store.selectedId) ?? null,
);

/** Miroir local : l'objet sélectionné du panneau secondaire (split). */
export const splitItem = computed<ItemDto | null>(
  () => store.items.find((i) => i.id === store.split.selectedId) ?? null,
);

/** UID composé (`type-contexte-numéro`, identique au PDF exporté) — repli
 * sur `id` si l'objet n'a pas d'entrée dans /api/uidmap. */
export function uidOf(id: string): string {
  return store.uidmap[id] || id;
}


/** Empile une édition (dédoublonnage par id+champ, la dernière gagne). */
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

/** Empile un lien `id --rel--> to` : reflet local immédiat + PENDING. */
export function pushLinks(id: string, rel: string, to: string): void {
  const item = store.items.find((i) => i.id === id);
  if (!item) return;
  const cur = item.links ?? [];
  if (cur.some((l) => l.rel === rel && l.to === to)) {
    store.status = "Lien déjà présent";
    return;
  }
  applyLocalLink(id, [...cur, { rel, to }]);
  store.pendingLinks = [
    ...store.pendingLinks.filter((p) => p.id !== id),
    { id, links: cur.concat({ rel, to }), baseRevision: item.revision },
  ];
}

/** Retrait d'un lien sortant : même mécanique (liste complète envoyée). */
export function removeLink(id: string, rel: string, to: string): void {
  const item = store.items.find((i) => i.id === id);
  if (!item) return;
  const links = (item.links ?? []).filter((l) => !(l.rel === rel && l.to === to));
  applyLocalLink(id, links);
  store.pendingLinks = [
    ...store.pendingLinks.filter((p) => p.id !== id),
    { id, links, baseRevision: item.revision },
  ];
}

/** Miroir local immédiat : l'édition est visible dans TOUTES les vues
 * (grille `store.items` ET objets des sections des deux documents). */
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

/** Miroir local des liens (Document ↔ Grille, deux panneaux). */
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

/** Miroir local des attributs. */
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

/** Réordonnancement : échange `attrs.ord` avec le voisin (↑ / ↓). */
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
      // Réordonnancement local immédiat.
      sec.items.splice(idx, 1, b);
      sec.items.splice(j, 1, a);
      return;
    }
  }
}

/** v0.1.6 — Renommage d'une section en place : champ `section` mis en file
 * PENDING pour TOUS les objets de la section (un Ctrl+S persiste tout). */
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

/** Coalescence : un PATCH par objet, champs regroupés. */
export function coalesce(): Map<string, { base: number; fields: Record<string, string> }> {
  const byId = new Map<string, { base: number; fields: Record<string, string> }>();
  for (const e of store.pending) {
    const cur = byId.get(e.id) ?? { base: e.baseRevision, fields: {} };
    cur.fields[e.field] = e.value;
    byId.set(e.id, cur);
  }
  return byId;
}

/** Envoi de la file (Ctrl+S / bouton) — en cas d'échec, PENDING est gardé. */
export async function saveNow(): Promise<void> {
  if (store.saving) return;
  if (store.pending.length + store.pendingLinks.length + store.pendingAttrs.length === 0) return;
  store.saving = true;
  const batch = [...store.pending];
  const batchLinks = [...store.pendingLinks];
  const batchAttrs = [...store.pendingAttrs];
  try {
    // UN SEUL PATCH par objet : scalaires + liens + attributs fusionnés
    // (deux appels successifs feraient bouger la révision entre-temps).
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
    store.status = `Enregistré : ${batch.length + batchLinks.length + batchAttrs.length} édition(s)`;
    await refreshDoc();
    if (store.split.open) await refreshSplit();
  } catch (err) {
    // PENDING conservé : l'utilisateur peut réessayer (règle zéro perte).
    store.status = `Échec : ${err instanceof Error ? err.message : String(err)} — éditions conservées`;
  } finally {
    store.saving = false;
  }
}

export function cancelPending(): void {
  const n = store.pending.length + store.pendingLinks.length + store.pendingAttrs.length;
  store.pending = [];
  store.pendingLinks = [];
  store.pendingAttrs = [];
  store.status = `Éditions annulées (${n})`;
}

/** Corps réels (markdown) — cache partagé Document ↔ Grille (v0.1.6).
 * v0.1.15 : les corps proviennent du DocView (sections DÉJÀ chargées avec
 * body_md) — plus AUCUN GET par objet au boot : sur le corpus de charge
 * (20 000 objets), la tempête de requêtes individuelles (~2 s/object côté
 * serveur, 404 pendant l'indexation initiale) sature le serveur et casse
 * le boot. Repli borné : GET individuel pour les rares objets du document
 * dont le DocView ne porterait pas le corps. */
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

/** UIDs composés (rechargé au boot ET après chaque Ctrl+S / création). */
export async function loadUidmap(): Promise<void> {
  store.uidmap = await api.uidmap().catch(() => ({}) as Record<string, string>);
}

/** v0.1.8 — workspaces imbriqués (GET /api/doctree, format `nodes`
 * récursif ; le serveur a normalisé l'ancien format `folders`). */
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

/** Tous les chemins de l'arbre (sélecteur → des documents) :
 * `Système`, `Système / Tests`, … */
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

/** Documents rangés dans un nœud, tous niveaux confondus. */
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

/** Persistance de l'arbre (PUT /api/doctree) puis rechargement. */
export async function saveDoctree(): Promise<void> {
  try {
    await api.putDoctree({ nodes: store.doctree.nodes });
  } catch (err) {
    store.status = `Arborescence refusée : ${err instanceof Error ? err.message : String(err)}`;
  }
  await loadDoctree();
}

/** Nouvel espace : sous `parentId`, ou à la racine si vide. */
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

/** Déplace un document vers un espace (id) ou « Non classés » (""). */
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

/** Supprime un espace : ses documents remontent au parent (ou « Non
 * classés » à la racine) et ses sous-espaces au niveau du parent — jamais
 * de perte de document. */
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
  store.status = "Espace supprimé — documents et sous-espaces remontés (rien n'est perdu)";
}

/** v0.1.8 — ouvre un document (sidebar, palette…) et mémorise le dernier
 * ouvert (restauré au boot, F5 stable). */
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

/** v0.1.7 — active le mode Comparaison inline (baseline → worktree). */
export async function loadCompare(from: string): Promise<void> {
  const data = await api.redlineJson(store.docId, from, "worktree");
  store.compare = { from, to: "worktree", data, baselineView: false };
}

/** Quitte le mode Comparaison. */
export function exitCompare(): void {
  store.compare = null;
}

/** Chargement / rechargement du document principal (après Ctrl+S, nav) —
 * la grille (miroir partagé) est rechargée avec, pour que les révisions
 * de base restent justes d'une sauvegarde à l'autre. v0.1.6 : bodies +
 * uidmap suivent (statement réel de la grille, UIDs à jour). */
export async function refreshDoc(): Promise<void> {
  if (!store.docId) return;
  // v0.1.8 — le document courant survit à un F5 (grille stable).
  try {
    localStorage.setItem(DOC_KEY, store.docId);
  } catch {
    /* stockage indisponible : repli sur le premier document */
  }
  store.doc = await api.docView(store.docId);
  const grid = await api.itemsAll();
  store.items = grid.items;
  await Promise.all([loadBodies(), loadUidmap()]);
}

/** Chargement / rechargement du document du panneau secondaire (split). */
export async function refreshSplit(): Promise<void> {
  if (!store.split.docId) return;
  store.split.doc = await api.docView(store.split.docId);
}

/** Rechargement complet du store SANS rechargement de page (après un
 * import Excel : bootstrap, document courant, miroir grille, split). */
export async function refreshAll(): Promise<void> {
  store.boot = await api.bootstrap();
  if (!store.docId) store.docId = store.boot.docs[0]?.id ?? "";
  await refreshDoc();
  if (store.split.open) await refreshSplit();
  await loadDoctree();
}

/** Ouverture / fermeture du Split View : repli automatique des panneaux
 * latéraux ◧/◨ sur écran ≤ 1440px, restauration à la fermeture. */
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
    store.status = "Split View : deux panneaux, même file PENDING";
  } else {
    store.split.open = false;
    if (store.savedSides) {
      store.leftOpen = store.savedSides.left;
      store.rightOpen = store.savedSides.right;
      store.savedSides = null;
    }
    store.status = "Split View fermé";
  }
}

/** Amorçage : bootstrap + premier document + vocabulaire de liens. */
const PROJECT_KEY = "tessagraph.projectId";

/** v0.1.11 — un boot qui échoue (fetch aborté deux fois sur des sockets
 * wedgées) ne doit jamais laisser l'UI en `status:""` sans issue : une
 * relance automatique (les rejeux sur socket saine ont prouvé qu'ils
 * réparent le wedge), puis un statut d'erreur honnête si ça persiste. */
export async function boot(forceProject?: string): Promise<void> {
  try {
    await bootInner(forceProject);
  } catch (err1) {
    store.status = "Rechargement…";
    try {
      await bootInner(forceProject);
    } catch {
      store.status = `Erreur de chargement : ${String(err1).slice(0, 80)}`;
    }
  }
}

async function bootInner(forceProject?: string): Promise<void> {
  // v0.1.11 — liste des projets (non scopée) + sélection persistée ; toutes
  // les requêtes suivantes passent sous /api/p/<projectId>/....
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
  // v0.1.8 — restaure le dernier document ouvert s'il existe toujours :
  // la grille « Document courant » montre le même document qu'avant le F5.
  const saved = (() => {
    try {
      return localStorage.getItem(DOC_KEY) ?? "";
    } catch {
      return "";
    }
  })();
  store.docId = store.boot.docs.some((d) => d.id === saved) ? saved : store.boot.docs[0]?.id ?? "";
  store.split.docId = store.boot.docs[1]?.id ?? store.docId;
  await refreshDoc(); // v0.1.15 : doc + miroir grille exhaustif (itemsAll) chargés UNE fois ici
  store.linkRels = (await api.linkrels().catch(() => null))?.rows ?? [];
  await Promise.all([loadDoctree()]);
  store.status = "Prêt";
}

/** v0.1.11 — document synthétique (ex. TRC) : lecture seule côté UI. */
export const docSynthetic = computed(
  () => !!store.boot?.docs.find((d) => d.id === store.docId)?.synthetic,
);

/** v0.1.11 — bascule de projet avec garde-fou PENDING (jamais de perte
 * silencieuse) : file non vide → modale (enregistrer / annuler / rester). */
export function switchProject(id: string): void {
  if (id === store.projectId || !id) return;
  if (store.pending.length + store.pendingLinks.length + store.pendingAttrs.length > 0) {
    store.projectGuard = { target: id };
    return;
  }
  void doSwitchProject(id);
}

/** Bascule effective : reset PENDING/split/compare, re-boot complet scopé. */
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
    /* stockage indisponible */
  }
  store.status = `Chargement projet ${id}…`;
  await boot(id);
}

/** Raccourci global Ctrl+S / Ctrl+K / Alt+S — câblé dans App.vue. */
export const pendingCount = computed(
  () => store.pending.length + store.pendingLinks.length + store.pendingAttrs.length,
);
