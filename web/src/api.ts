/**
 * Couche API typée — les DTOs miroir de `crates/tessagraph-dto` (le contrat
 * serde partagé), consommés par le store. Aucune logique métier ici : des
 * types et des appels fetch.
 */

export interface BootstrapDto {
  project: { name: string; key: string };
  kinds: { kind: string; label: string; prefix: string }[];
  statuses: string[];
  workflow: Record<string, string[]>;
  docs: { id: string; title: string; kind?: string; synthetic?: boolean }[];
  attr_keys: string[];
  total: number;
  kind_counts: Record<string, number>;
  by_status: Record<string, number>;
  trace?: { cycles: number; orphans: number };
  baselines?: { name: string; at?: string }[];
}

export interface LinkDto {
  rel: string;
  to: string;
}

export interface LinkRelDto {
  rel: string;
  from: string;
  to: string;
}

export interface LinkRelsDto {
  rows: LinkRelDto[];
  total: number;
}

export interface ItemDto {
  id: string;
  uid: string;
  kind: string;
  title: string;
  status: string;
  revision: number;
  owner: string;
  doc: string;
  section: string;
  context: string;
  readonly?: boolean;
  links?: LinkDto[];
  attrs?: Record<string, string>;
}

export interface ItemFullDto extends ItemDto {
  body_md: string;
}

export interface DocSection {
  name: string;
  items: ItemDto[];
}

export interface DocView {
  id: string;
  title: string;
  sections: DocSection[];
}

export interface GridItemsDto {
  items: ItemDto[];
  /** v0.1.15 — total serveur (toutes pages confondues), renvoyé par /items. */
  total?: number;
}

export interface SearchHit {
  id: string;
  title: string;
  snippet?: string;
}

export interface TraceAnalysis {
  cycles: string[][];
  orphans: string[];
}

export interface BaselineRowDto {
  name: string;
  created?: string;
  scope?: string;
  items?: number;
  docs?: number;
  vcs?: string;
}

export interface BaselinesDto {
  rows: BaselineRowDto[];
  total: number;
}

/** v0.1.7 — redline JSON (diff inline façon Oxynote). */
export interface CompareItem { id: string; kind: string; title: string; section?: string; }
export interface CompareField { field: string; label: string; from: string; to: string; }
export interface CompareSegment { op: "equal" | "insert" | "delete"; text: string; }
export interface CompareChanged {
  id: string; kind: string; title: string;
  moved?: { from: string; to: string } | null;
  fields: CompareField[];
  segments: CompareSegment[];
}
export interface CompareDto {
  doc_id: string; from: string; to: string;
  counts: { added: number; removed: number; changed: number };
  added: CompareItem[]; removed: CompareItem[]; changed: CompareChanged[];
}

export interface ImportResultDto {
  imported: number;
  table: string;
}

export interface PatchOutcomeDto {
  ok: boolean;
  status?: string;
  message?: string;
}

export interface CreateItemResultDto {
  id?: string;
}

export interface CommentThreadDto {
  uid?: number;
  item?: string;
  author?: string;
  body?: string;
  resolved?: boolean;
  [k: string]: unknown;
}

export interface CommentsDto {
  id?: string;
  threads: CommentThreadDto[];
  approvals?: unknown[];
}

export interface HistoryDto {
  id: string;
  fields: Record<string, unknown>;
  revisions: { revision?: number; at?: string; actor?: string; fields?: Record<string, unknown>; [k: string]: unknown }[];
}

/** Champ édité, empilé dans la file PENDING (dédoublonné par id+champ). */
export interface PendingEdit {
  id: string;
  field: string;
  value: string;
  baseRevision: number;
}

export interface PatchBody {
  actor: string;
  base_revision: number;
  title?: string;
  status?: string;
  context?: string;
  owner?: string;
  section?: string;
  body_md?: string;
  links?: LinkDto[];
  attrs?: Record<string, string>;
}

/** v0.1.11 — routage multi-projets : `projectId` fixé par le store au boot
 * et à chaque bascule ; toutes les requêtes métier passent sous
 * `/api/p/<projectId>/...`. Vide → `/api` (projet par défaut). */
export const routing = { projectId: "" };
const base = (): string => (routing.projectId ? `/api/p/${routing.projectId}` : "/api");
/** fetch métier : préfixe automatique par projet. */
/** v0.1.11 — limiteur de concurrence : le boot déclenche ~30 requêtes en
 * rafale (bootstrap, doc, 23 corps d'objets, items, linkrels, doctree…).
 * Au-delà de 6 connexions/host, Chromium met les suivantes en file d'attente
 * et une socket keep-alive bloquée peut les y laisser indéfiniment (observé
 * en sonde : `boot()` pend, page blanche, aucun `[acc]` côté serveur).
 * On borne à 4 fetchs simultanés — chaque réponse libère son créneau. */
const MAX_INFLIGHT = 4;
let inflight = 0;
const waiters: (() => void)[] = [];
async function withSlot<T>(fn: () => Promise<T>): Promise<T> {
  if (inflight >= MAX_INFLIGHT) {
    await new Promise<void>((resolve) => waiters.push(resolve));
  }
  inflight++;
  try {
    return await fn();
  } finally {
    inflight--;
    waiters.shift()?.();
  }
}

/** v0.1.11 — fetch gardé : timeout 8 s (abort) puis rejeu UNE fois sur un
 * socket sain — uniquement sur l'abort que nous provoquons (jamais sur une
 * erreur réseau : pas de double POST accidentel). `retries = 0` pour les
 * POST non idempotents (création de projet : un 409 au rejeu serait pire
 * qu'une erreur visible). */
async function fetchGuarded(url: string, init?: RequestInit, retries = 1, timeoutMs = 4_000): Promise<Response> {
  return withSlot(async () => {
    for (let attempt = 0; ; attempt++) {
      const ctrl = new AbortController();
      const timer = setTimeout(() => ctrl.abort(), timeoutMs);
      try {
        return await fetch(url, { ...init, signal: ctrl.signal });
      } catch (err) {
        const aborted = err instanceof DOMException && err.name === "AbortError";
        if (aborted && attempt < retries) continue;
        throw err;
      } finally {
        clearTimeout(timer);
      }
    }
  });
}

const jfetch = (path: string, init?: RequestInit): Promise<Response> =>
  fetchGuarded(`${base()}${path.startsWith("/") ? "" : "/"}${path}`, init);

async function json<T>(resp: Response): Promise<T> {
  if (!resp.ok) throw new Error(`HTTP ${resp.status} : ${await resp.text()}`);
  return (await resp.json()) as T;
}

export interface ProjectInfoDto {
  id: string;
  name: string;
  default?: boolean;
}

export interface ProjectsDto {
  multi_project_mode: boolean;
  default_id: string;
  projects: ProjectInfoDto[];
}

export const api = {
  /** v0.1.11 — projets : niveau registre, JAMAIS scopé. Passe par le fetch
   * gardé : c'est la PREMIÈRE requête de chaque boot — sans timeout, une
   * socket wedgée laissait `boot()` pendre en `status:""` pour toujours. */
  projects: () => fetchGuarded("/api/projects").then((r) => json<ProjectsDto>(r)),
  createProject: (id: string, name: string) =>
    fetchGuarded("/api/projects", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ id, name }),
    }, 0).then((r) => json<ProjectInfoDto>(r)),

  bootstrap: () => jfetch("/bootstrap").then((r) => json<BootstrapDto>(r)),
  docView: (id: string) =>
    // v0.1.9 — le serveur sérialise le DocViewDto typé { doc: { id, title },
    // sections, count } ; l'adaptateur normalise vers le DocView à plat
    // attendu par le store (bug : doc.title undefined → h1.doctitle vide,
    // hauteur nulle, E2E bloquée au clic du titre).
    jfetch(`doc/${encodeURIComponent(id)}`)
      .then((r) => json<Partial<DocView> & { doc?: { id: string; title: string } }>(r))
      .then((d): DocView => ({
        id: d.id ?? d.doc?.id ?? id,
        title: d.title ?? d.doc?.title ?? "",
        sections: d.sections ?? [],
      })),
  items: () =>
    jfetch("/items").then((r) => json<GridItemsDto>(r)),
  /** v0.1.15 — grille exhaustive : le serveur pagine /items (défaut 200,
   * max 2 000 par appel) ; on boucle `offset` jusqu'à épuiser `total` pour
   * que la Vue Grille montre TOUS les objets (RevoGrid virtualise les
   * lignes). La borne 2 000/appel est respectée (jamais de contournement). */
  itemsAll: async (): Promise<GridItemsDto> => {
    const PAGE = 2_000;
    const first = await jfetch(`/items?limit=${PAGE}`).then((r) => json<GridItemsDto>(r));
    const out = [...first.items];
    const total = first.total ?? out.length;
    while (out.length < total) {
      const page = await jfetch(`/items?limit=${PAGE}&offset=${out.length}`).then((r) => json<GridItemsDto>(r));
      if (!page.items.length) break;
      out.push(...page.items);
    }
    return { items: out, total };
  },
  item: (id: string) =>
    jfetch(`item/${encodeURIComponent(id)}`).then((r) =>
      json<ItemFullDto>(r),
    ),
  search: (q: string) =>
    jfetch(`search?q=${encodeURIComponent(q)}`).then((r) =>
      json<{ rows: SearchHit[] }>(r),
    ),
  trace: () =>
    jfetch("/trace/analysis").then((r) => json<TraceAnalysis>(r)),
  linkrels: () =>
    jfetch("/linkrels").then((r) => json<LinkRelsDto>(r)),
  baselines: () =>
    jfetch("/baselines").then((r) => json<BaselinesDto>(r)),
  createBaseline: (name: string) =>
    jfetch("/baselines", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ name }),
    }).then((r) => json<Record<string, unknown>>(r)),
  /** v0.1.6 — UIDs composés (id → `type-contexte-numéro`, comme le PDF). */
  uidmap: () =>
    jfetch("/uidmap").then((r) => json<Record<string, string>>(r)),
  /** v0.1.8 — workspaces imbriqués (arbre récursif ; le serveur normalise
   * l'ancien format `folders` à la lecture). */
  doctree: () => jfetch("/doctree").then((r) => json<{ nodes?: unknown[] }>(r)),
  putDoctree: (tree: { nodes: unknown[] }) =>
    jfetch("/doctree", {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(tree),
    }).then((r) => json<Record<string, unknown>>(r)),
  history: (id: string) =>
    jfetch(`history?id=${encodeURIComponent(id)}`).then((r) => json<HistoryDto>(r)),
  comments: (id: string) =>
    jfetch(`comments?id=${encodeURIComponent(id)}`).then((r) => json<CommentsDto>(r)),
  addComment: (payload: Record<string, unknown>) =>
    jfetch("/comments", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    }).then((r) => json<Record<string, unknown>>(r)),
  docspec: (id: string) =>
    jfetch(`docspec/${encodeURIComponent(id)}`).then((r) => json<Record<string, unknown>>(r)),
  putDocspec: (id: string, spec: Record<string, unknown>) =>
    jfetch(`docspec/${encodeURIComponent(id)}`, {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(spec),
    }).then((r) => json<Record<string, unknown>>(r)),

  /** Création d'objet (`POST /api/item`) — renvoie l'id du nouvel objet. */
  createItem: async (payload: { kind: string; title: string; doc?: string; attrs?: Record<string, string> }): Promise<string> => {
    const resp = await jfetch("/item", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    });
    const text = await resp.text();
    if (!resp.ok) throw new Error(`HTTP ${resp.status} : ${text}`);
    let id = "";
    try {
      id = (JSON.parse(text) as CreateItemResultDto).id ?? "";
    } catch {
      /* réponse non-JSON : extraction par regex ci-dessous */
    }
    if (!id) {
      // Scan linéaire (jetons alphanumériques) + test ancré : évite le
      // backtracking super-linéaire de /[A-Za-z]+-\d+/g (ReDoS).
      const tokens = text.match(/[A-Za-z0-9-]+/g)?.filter((t) => /^[A-Za-z]+-[0-9]+$/.test(t));
      id = tokens ? (tokens[tokens.length - 1] ?? "") : "";
    }
    if (!id) throw new Error(`id introuvable dans : ${text.slice(0, 120)}`);
    return id;
  },

  traceImpactUrl: (id: string) => `${base()}/trace/impact?id=${encodeURIComponent(id)}`,
  diagramSvgUrl: (id: string) => `${base()}/doc/${encodeURIComponent(id)}/diagram.svg`,
  diagramPdfUrl: (id: string, format: "a3" | "a4") =>
    `/api/doc/${encodeURIComponent(id)}/diagram.pdf?format=${format}`,
  docPdfUrl: (id: string) => `${base()}/doc/${encodeURIComponent(id)}/export.pdf`,
  docXlsxUrl: (id: string) => `${base()}/doc/${encodeURIComponent(id)}/export.xlsx`,
  redlineUrl: (id: string, from: string, to: string) =>
    `/api/doc/${encodeURIComponent(id)}/redline.pdf?from=${encodeURIComponent(from)}&to=${encodeURIComponent(to)}`,

  /** v0.1.7 — redline JSON (diff inline façon Oxynote dans la Vue Document).
   * v0.1.15 — garde élargie à 120 s : sur un gros document (167 objets et
   * plus) le calcul serveur dépasse le timeout par défaut de 4 s, et la
   * modale/le clic de baseline laissaient la comparaison mourir en silence. */
  redlineJson: (id: string, from: string, to: string) =>
    fetchGuarded(`${base()}/doc/${encodeURIComponent(id)}/redline?from=${encodeURIComponent(from)}&to=${encodeURIComponent(to)}`, undefined, 1, 120_000).then((r) => json<CompareDto>(r)),

  /** PATCH d'un objet (file PENDING vidée par le store, jamais au blur). */
  patch: (id: string, body: PatchBody) =>
    jfetch(`item/${encodeURIComponent(id)}`, {
      method: "PATCH",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    }).then((r) => json<PatchOutcomeDto>(r)),

  /**
   * Import Excel (modale Importer) — octets bruts, nom sanitisé côté
   * serveur ; réponse 200 = réingestion terminée.
   */
  importXlsx: (name: string, bytes: ArrayBuffer) =>
    jfetch(`import/xlsx?name=${encodeURIComponent(name)}`, {
      method: "POST",
      headers: { "Content-Type": "application/octet-stream" },
      body: bytes,
    }).then((r) => json<ImportResultDto>(r)),
};
