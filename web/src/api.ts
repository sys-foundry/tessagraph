/**
 * Typed API layer — DTOs mirroring `crates/tessagraph-dto` (the shared
 * serde contract), consumed by the store. No business logic here: just
 * types and fetch calls.
 */

export interface BootstrapDto {
  project: { name: string; key: string; accent?: string };
  kinds: { kind: string; label: string; prefix: string; icon?: string }[];
  statuses: string[];
  workflow: Record<string, string[]>;
  docs: { id: string; title: string; kinds?: string[]; synthetic?: boolean }[];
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

/** One row for each pair of types that the relation joins. */
export interface LinkRelDto {
  rel: string;
  /** Words shown. */
  label?: string;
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
  /** Statement: always in a document, on request in the grid. */
  body_md?: string;
  readonly?: boolean;
  links?: LinkDto[];
  attrs?: Record<string, string>;
}

export interface ItemFullDto extends ItemDto {
  body_md: string;
  /** Revision and digest of what this answer holds: sent back with a decision or
   * an acceptance, it says what was read. */
  content: string;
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
  /** v0.1.15 — server total (all pages), returned by /items. */
  total?: number;
}

export interface SearchHit {
  id: string;
  title: string;
  snippet?: string;
}

/** How many there are: the lists themselves can hold most of the project. */
export interface TraceCounts {
  cycles: number;
  orphans: number;
}

export interface TraceItem {
  id: string;
  title: string;
  kind: string;
  status: string;
}

/** Items of a type, each with those it is linked to, in either direction. */
export interface LinkedDto {
  /** Rows that match, all pages included. */
  total: number;
  /** Items that lack a link to at least one of the types asked for. */
  missing: number;
  items: (TraceItem & { linked: TraceItem[] })[];
}

/** Which rows of the grid to read, and where to start. */
export interface ItemsQuery {
  doc?: string;
  kind?: string;
  status?: string;
  /** The statements come only when asked for. */
  bodies?: boolean;
  offset?: number;
}

/** Rows of one answer: the most that the server gives. */
const PAGE = 2_000;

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

/** v0.1.7 — JSON redline (Oxynote-style inline diff). */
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

/** A field that the server did not take, and why. */
export interface PatchConflictDto {
  field: string;
  reason?: string;
  changed_at_revision?: number;
  current?: unknown;
}

/** A save can be accepted in part: `applied` and `conflicts` name fields. */
export interface PatchOutcomeDto {
  ok: boolean;
  id: string;
  revision: number;
  applied: string[];
  conflicts: PatchConflictDto[];
  status?: string;
  note?: string;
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

/** A decision on one revision of an item. */
export interface ApprovalDto {
  actor: string;
  meaning: string;
  revision: number;
  /** Milliseconds since 1970. */
  at: string;
  /** Digest of the text decided on; null before 0.2.0. */
  content?: string | null;
}

export interface CommentsDto {
  id?: string;
  threads: CommentThreadDto[];
  approvals?: ApprovalDto[];
}

/** What a link is worth today. */
export interface LinkStateDto extends LinkDto {
  state: "accepted" | "changed" | "unrecorded" | "missing" | "obsolete";
  accepted_revision?: number;
  /** The target as it is now, to send back as `seen`. */
  current?: string;
}

export interface HistoryDto {
  id: string;
  fields: Record<string, unknown>;
  revisions: { revision?: number; at?: string; actor?: string; fields?: Record<string, unknown>; [k: string]: unknown }[];
}

/** Edited field, stacked in the PENDING queue (deduped by id+field). */
export interface PendingEdit {
  id: string;
  field: string;
  value: string;
  /** Revision that the author of the edit had in front of them. */
  baseRevision: number;
  /** Why the server did not take it, once a save was tried. */
  refused?: string;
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

/** v0.1.11 — multi-project routing: `projectId` set by the store at boot
 * and on every switch; all business requests go under
 * `/api/p/<projectId>/...`. Empty -> `/api` (default project). */
export const routing = {
  projectId: "",
  /** Login of the person this page was made for. */
  user: (): string => "",
  /** Called when the server no longer knows who asks, or knows someone else. */
  onSignedOut: (): void => {},
};
export const base = (): string => (routing.projectId ? `/api/p/${routing.projectId}` : "/api");
/** Business fetch: automatic per-project prefix. */
/** v0.1.11 — concurrency limiter: the boot fires ~30 requests in
 * a burst (bootstrap, doc, 23 item bodies, items, linkrels, doctree...).
 * Beyond 6 connections/host, Chromium queues the following ones
 * and a wedged keep-alive socket can leave them there forever (observed
 * in the probe: `boot()` hangs, blank page, no `[acc]` server-side).
 * We cap at 4 simultaneous fetches — each response frees its slot. */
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

/** A refusal here is about what was typed, not about the session. */
const SIGNING_IN = ["/api/auth/login", "/api/auth/invitation"];

/** v0.1.11 — guarded fetch: timeout (abort), then ONE replay on a healthy
 * socket. Only reads are replayed: a write whose answer is late may well
 * have been done, and sending it again would do it twice. */
async function fetchGuarded(url: string, init?: RequestInit, timeoutMs?: number): Promise<Response> {
  const reads = (init?.method ?? "GET") === "GET";
  const retries = reads ? 1 : 0;
  timeoutMs ??= reads ? 4_000 : 60_000;
  // Another tab may have signed someone else in: the server then refuses.
  const headers = new Headers(init?.headers);
  const user = routing.user();
  if (user) headers.set("X-Tessagraph-User", user);
  return withSlot(async () => {
    for (let attempt = 0; ; attempt++) {
      const ctrl = new AbortController();
      const timer = setTimeout(() => ctrl.abort(), timeoutMs);
      try {
        const resp = await fetch(url, { ...init, headers, signal: ctrl.signal });
        if (resp.status === 401 && !SIGNING_IN.includes(url)) routing.onSignedOut();
        return resp;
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

/** `from`: the project that the request belongs to, the current one unless a
 * suite of requests started in another. */
const jfetch = (path: string, init?: RequestInit, from = base()): Promise<Response> =>
  fetchGuarded(`${from}${path.startsWith("/") ? "" : "/"}${path}`, init);

async function json<T>(resp: Response): Promise<T> {
  if (!resp.ok) throw new HttpError(resp.status, await resp.text());
  return (await resp.json()) as T;
}

/** An answer of the server that is not a success. */
export class HttpError extends Error {
  readonly status: number;
  /** Fields that the server refused, when it says so. */
  readonly conflicts: PatchConflictDto[];

  constructor(status: number, body: string) {
    let detail = body;
    let conflicts: PatchConflictDto[] = [];
    try {
      const parsed = JSON.parse(body) as {
        error?: string;
        message?: string;
        current?: { conflicts?: PatchConflictDto[] };
      };
      detail = parsed.message ?? parsed.error ?? body;
      conflicts = parsed.current?.conflicts ?? [];
    } catch {
      /* not JSON: the text is the message */
    }
    super(`HTTP ${status}: ${detail}`);
    this.status = status;
    this.conflicts = conflicts;
  }
}

/** What the administration changes: name and colour of the project. */
export interface SettingsDto {
  name: string;
  key: string;
  accent: string;
  accents: string[];
  version: string;
}

export interface AttrDef {
  id: string;
  label: string;
  type: "text" | "long_text" | "number" | "bool" | "date" | "enum" | "ref";
  options: string[];
  target: string;
  required: boolean;
  default: string;
  help: string;
  column: boolean;
}

export interface ItemType {
  id: string;
  label: string;
  plural: string;
  prefix: string;
  color: string;
  icon: string;
  attrs: AttrDef[];
  card: string;
}

export interface LinkType {
  id: string;
  label: string;
  inverse: string;
  from: string[];
  to: string[];
  cardinality: string;
  help: string;
  required_from: string[];
}

export interface Branding {
  header_left: string;
  header_center: string;
  header_right: string;
  footer_left: string;
  footer_center: string;
  footer_right: string;
  paper: string;
  logo: string;
  accent: string;
  draft_banner: string;
}

export interface SchemaDto {
  types: ItemType[];
  links: LinkType[];
  branding: Branding;
  counts: Record<string, number>;
}

/** Status -> statuses that it can go to. */
export type Transitions = Record<string, string[]>;

export interface WorkflowDto {
  default: Transitions;
  types: Record<string, { own: boolean; map: Transitions }>;
}

export interface DocTypesDto {
  types: { id: string; label: string; template: string }[];
  templates: string[];
}

export interface ProjectInfoDto {
  id: string;
  name: string;
  default?: boolean;
  /** Role of the person who asks, on a server with accounts. */
  role?: Role;
}

export type Role = "reader" | "author" | "reviewer" | "admin";

export interface ProjectsDto {
  multi_project_mode: boolean;
  default_id: string;
  projects: ProjectInfoDto[];
}

const put = (path: string, body: unknown, from?: string): Promise<Record<string, unknown>> =>
  jfetch(path, {
    method: "PUT",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  }, from).then((r) => json<Record<string, unknown>>(r));

/** Someone with an account. */
export interface PersonDto {
  login: string;
  name: string;
  server_admin: boolean;
  /** Signs in through the identity provider: no password here. */
  external: boolean;
}

const post = <T>(path: string, body: unknown): Promise<T> =>
  fetchGuarded(path, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  }).then((r) => json<T>(r));

/** Signing in and out: the same for every project. */
export const sessionApi = {
  me: () =>
    fetchGuarded("/api/auth/me").then((r) =>
      json<{ accounts: boolean; provider?: boolean; user?: PersonDto | null }>(r)),
  signIn: (login: string, password: string) => post<{ user: PersonDto }>("/api/auth/login", { login, password }),
  accept: (invitation: string, password: string) =>
    post<{ user: PersonDto }>("/api/auth/invitation", { invitation, password }),
  signOut: () => post<{ ok: boolean }>("/api/auth/logout", {}),
  changePassword: (current: string, password: string) =>
    post<{ user: PersonDto }>("/api/auth/password", { current, password }),
};

/** Everything about someone that the administrators of the server see. */
export interface AccountDto extends PersonDto {
  active: boolean;
  /** Has not chosen a password yet. */
  invited: boolean;
}

/** Secret of an invitation: the server shows it once. */
export interface InvitationDto {
  login: string;
  invitation: string;
}

export interface GrantDto {
  kind: "user" | "group";
  subject: string;
  project: string;
  role: Role;
}

export interface TokenDto {
  id: number;
  name: string;
  project: string;
  role: Role;
  expires_at: number;
}

export interface JournalRowDto {
  seq: number;
  at: number;
  actor: string;
  action: string;
  project: string;
  target: string;
  outcome: string;
}

export interface JournalQuery {
  actor?: string;
  project?: string;
  before?: number;
}

const journalUrl = (path: string, q: JournalQuery): string => {
  const given = Object.entries(q).filter(([, v]) => v).map(([k, v]) => [k, String(v)]);
  return `/api/admin/${path}?${new URLSearchParams(given)}`;
};
const send = <T>(method: string, path: string, body?: unknown): Promise<T> =>
  fetchGuarded(path, {
    method,
    ...(body === undefined ? {} : { headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) }),
  }).then((r) => json<T>(r));
const rowsOf = <T>(path: string): Promise<T[]> => send<{ rows: T[] }>("GET", path).then((r) => r.rows);
const user = (login: string): string => `/api/admin/users/${encodeURIComponent(login)}`;

/** Accounts, roles, tokens and journal: they belong to the server, not to the
 * project on screen. */
export const accountsApi = {
  users: () => rowsOf<AccountDto>("/api/admin/users"),
  addUser: (body: { login: string; name: string; server_admin: boolean }) => post<InvitationDto>("/api/admin/users", body),
  changeUser: (login: string, body: { active?: boolean; server_admin?: boolean }) => send<{ ok: boolean }>("PATCH", user(login), body),
  invite: (login: string) => post<InvitationDto>(`${user(login)}/invitation`, {}),
  endSessions: (login: string) => send<{ ok: boolean }>("DELETE", `${user(login)}/sessions`),
  grants: (project: string) => rowsOf<GrantDto>(`/api/admin/roles?project=${encodeURIComponent(project)}`),
  /** Without a role, it is taken back. */
  setRole: (body: Omit<GrantDto, "role"> & { role: Role | null }) => send<{ ok: boolean }>("PUT", "/api/admin/roles", body),
  tokens: () => rowsOf<TokenDto>("/api/auth/tokens"),
  addToken: (body: { name: string; project: string; role: Role; days: number }) => post<{ token: string }>("/api/auth/tokens", body),
  revokeToken: (id: number) => send<{ ok: boolean }>("DELETE", `/api/auth/tokens/${id}`),
  journal: (q: JournalQuery) => rowsOf<JournalRowDto>(journalUrl("journal", q)),
  journalCsvUrl: (q: JournalQuery) => journalUrl("journal.csv", q),
  verifyJournal: () => send<{ entries: number; last_hash: string; broken_at: number | null }>("GET", "/api/admin/journal/verification"),
};

export const api = {
  /** v0.1.11 — projects: registry level, NEVER scoped. Goes through the
   * guarded fetch: it is the FIRST request of every boot — without a
   * timeout, a wedged socket left `boot()` hanging in `status:""` forever. */
  projects: () => fetchGuarded("/api/projects").then((r) => json<ProjectsDto>(r)),
  createProject: (id: string, name: string) =>
    fetchGuarded("/api/projects", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ id, name }),
    }).then((r) => json<ProjectInfoDto>(r)),

  settings: () => jfetch("/settings").then((r) => json<SettingsDto>(r)),
  putSettings: (body: { name: string; accent: string }, from?: string) => put("/settings", body, from),
  schema: () => jfetch("/schema").then((r) => json<SchemaDto>(r)),
  putSchema: (body: Pick<SchemaDto, "types" | "links" | "branding">, from?: string) => put("/schema", body, from),
  workflow: () => jfetch("/workflow").then((r) => json<WorkflowDto>(r)),
  /** A `null` type follows the common rules again. */
  putWorkflow: (body: { default: Transitions; types: Record<string, Transitions | null> }, from?: string) => put("/workflow", body, from),
  doctypes: () => jfetch("/doctypes").then((r) => json<DocTypesDto>(r)),
  exportPreviewUrl: (doc: string) => `${base()}/export/preview?doc=${encodeURIComponent(doc)}`,

  bootstrap: () => jfetch("/bootstrap").then((r) => json<BootstrapDto>(r)),
  docView: (id: string) =>
    // v0.1.9 — the server serializes the typed DocViewDto { doc: { id, title },
    // sections, count }; the adapter normalizes to the flat DocView
    // expected by the store (bug: doc.title undefined -> empty h1.doctitle,
    // zero height, E2E stuck on the title click).
    jfetch(`doc/${encodeURIComponent(id)}`)
      .then((r) => json<Partial<DocView> & { doc?: { id: string; title: string } }>(r))
      .then((d): DocView => ({
        id: d.id ?? d.doc?.id ?? id,
        title: d.title ?? d.doc?.title ?? "",
        sections: d.sections ?? [],
      })),
  /** One page of the grid, with the total of the rows that match. */
  items: (q: ItemsQuery = {}) => {
    const params = new URLSearchParams({ limit: String(PAGE) });
    for (const [name, value] of Object.entries(q)) {
      if (value) params.set(name, value === true ? "1" : String(value));
    }
    return jfetch(`/items?${params}`).then((r) => json<GridItemsDto>(r));
  },
  /** Every row of a document, page after page. */
  docItems: async (doc: string): Promise<ItemDto[]> => {
    const out: ItemDto[] = [];
    for (;;) {
      const page = await api.items({ doc, offset: out.length });
      out.push(...page.items);
      if (!page.items.length || out.length >= (page.total ?? 0)) return out;
    }
  },
  item: (id: string, from = base()) =>
    jfetch(`item/${encodeURIComponent(id)}`, undefined, from).then((r) =>
      json<ItemFullDto>(r),
    ),
  search: (q: string) =>
    jfetch(`search?q=${encodeURIComponent(q)}`).then((r) =>
      json<{ rows: SearchHit[] }>(r),
    ),
  /** Targets for a link: by identifier first, then by words. */
  suggest: (q: string) =>
    jfetch(`suggest?q=${encodeURIComponent(q)}`).then((r) => json<{ rows: SearchHit[] }>(r)),
  trace: () =>
    jfetch("/trace/analysis?counts=1").then((r) => json<TraceCounts>(r)),
  linked: (kind: string, others: string[], missing: boolean, offset: number, limit: number) =>
    jfetch(`/trace/linked?${new URLSearchParams({ kind, others: others.join(","), missing: missing ? "1" : "", offset: String(offset), limit: String(limit) })}`).then((r) => json<LinkedDto>(r)),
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
  /** v0.1.8 — nested workspaces (recursive tree; the server normalizes
   * the legacy `folders` format on read). */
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
  addApproval: (payload: { item: string; actor: string; meaning: string; seen: string }) =>
    jfetch("/approvals", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    }).then((r) => json<{ ok: boolean }>(r)),
  linkStates: (id: string) =>
    jfetch(`links/state?id=${encodeURIComponent(id)}`).then((r) => json<{ id: string; rows: LinkStateDto[] }>(r)),
  acceptLink: (payload: LinkDto & { item: string; actor: string; seen: string }) =>
    jfetch("/links/accept", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    }).then((r) => json<{ ok: boolean; id: string; revision: number }>(r)),
  docspec: (id: string) =>
    jfetch(`docspec/${encodeURIComponent(id)}`).then((r) => json<Record<string, unknown>>(r)),
  putDocspec: (id: string, spec: Record<string, unknown>, from?: string) => put(`docspec/${encodeURIComponent(id)}`, spec, from),

  /** Item creation (`POST /api/item`) — returns the new item's id. */
  createItem: async (payload: { kind: string; title: string; doc?: string; attrs?: Record<string, string> }, from = base()): Promise<string> => {
    const resp = await jfetch("/item", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    }, from);
    const text = await resp.text();
    if (!resp.ok) throw new HttpError(resp.status, text);
    let id = "";
    try {
      id = (JSON.parse(text) as CreateItemResultDto).id ?? "";
    } catch {
      /* non-JSON response: regex extraction below */
    }
    if (!id) {
      // Linear scan (alphanumeric tokens) + anchored test: avoids the
      // super-linear backtracking of /[A-Za-z]+-\d+/g (ReDoS).
      const tokens = text.match(/[A-Za-z0-9-]+/g)?.filter((t) => /^[A-Za-z]+-[0-9]+$/.test(t));
      id = tokens ? (tokens[tokens.length - 1] ?? "") : "";
    }
    if (!id) throw new Error(`id not found in: ${text.slice(0, 120)}`);
    return id;
  },

  traceImpactUrl: (id: string) => `${base()}/trace/impact?id=${encodeURIComponent(id)}`,
  diagramSvgUrl: (id: string, folio = 1) => `${base()}/doc/${encodeURIComponent(id)}/diagram.svg?folio=${folio}`,
  /** Number of folios of a diagram: the server writes it on the drawing. */
  diagramFolios: (id: string, folio = 1) =>
    jfetch(`doc/${encodeURIComponent(id)}/diagram.svg?folio=${folio}`)
      .then((r) => (r.ok ? r.text() : ""))
      .then((svg) => Number(/data-folios="(\d+)"/.exec(svg)?.[1] ?? 1)),
  diagramPdfUrl: (id: string, format: "a3" | "a4") =>
    `${base()}/doc/${encodeURIComponent(id)}/diagram.pdf?format=${format}`,
  docPdfUrl: (id: string) => `${base()}/doc/${encodeURIComponent(id)}/export.pdf`,
  docXlsxUrl: (id: string) => `${base()}/doc/${encodeURIComponent(id)}/export.xlsx`,
  redlineUrl: (id: string, from: string, to: string) =>
    `${base()}/doc/${encodeURIComponent(id)}/redline.pdf?from=${encodeURIComponent(from)}&to=${encodeURIComponent(to)}`,

  /** v0.1.7 — JSON redline (Oxynote-style inline diff in the Document View).
   * v0.1.15 — guard widened to 120 s: on a large document (167 items and
   * more) the server computation exceeds the default 4 s timeout, and the
   * modal/baseline click let the compare die silently. */
  redlineJson: (id: string, from: string, to: string) =>
    fetchGuarded(`${base()}/doc/${encodeURIComponent(id)}/redline?from=${encodeURIComponent(from)}&to=${encodeURIComponent(to)}`, undefined, 120_000).then((r) => json<CompareDto>(r)),

  /** PATCH of an item (PENDING queue drained by the store, never on blur). */
  patch: (id: string, body: PatchBody, from = base()) =>
    jfetch(`item/${encodeURIComponent(id)}`, {
      method: "PATCH",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    }, from).then((r) => json<PatchOutcomeDto>(r)),

  /**
   * Excel import (Import modal) — raw bytes, name sanitized
   * server-side; a 200 response = reingestion complete.
   */
  importXlsx: (name: string, bytes: ArrayBuffer) =>
    jfetch(`import/xlsx?name=${encodeURIComponent(name)}`, {
      method: "POST",
      headers: { "Content-Type": "application/octet-stream" },
      body: bytes,
    }).then((r) => json<ImportResultDto>(r)),

  /** v0.1.20 — generic trash (kind: item | doc | collection | table). */
  trashMove: (kind: "item" | "doc" | "collection" | "table", id: string) =>
    jfetch("/trash", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ kind, id }),
    }).then((r) => json<Record<string, unknown>>(r)),
  trashList: () =>
    jfetch("/trash").then((r) =>
      json<{ items: { kind: string; id: string; title: string; label: string }[] }>(r),
    ),
  trashRestore: (kind: "item" | "doc" | "collection" | "table", id: string) =>
    jfetch("/trash/restore", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ kind, id }),
    }).then((r) => json<Record<string, unknown>>(r)),
  /** New section: it exists through its first item. Both requests go to the
   * project where it was asked, even if another one is opened meanwhile. */
  createSection: async (name: string, kind: string, doc: string): Promise<string> => {
    const from = base();
    const id = await api.createItem({ kind, title: `Section ${name}`, doc }, from);
    await api.patch(id, { actor: "local", base_revision: 1, section: name }, from);
    return id;
  },
  /** Duplication (paste): new id, same document/type/title/attrs + body, in
   * the project of the original. */
  duplicateItem: async (id: string): Promise<string> => {
    const from = base();
    const it = await api.item(id, from);
    const nid = await api.createItem({
      kind: it.kind ?? "requirement",
      title: `${it.title ?? id} (copy)`,
      doc: it.doc,
      attrs: it.attrs ?? {},
    }, from);
    if (it.body_md) await api.patch(nid, { actor: "paste", base_revision: 1, body_md: it.body_md }, from);
    return nid;
  },
  deleteProject: (id: string) =>
    fetchGuarded(`/api/projects?id=${encodeURIComponent(id)}`, { method: "DELETE" }).then((r) =>
      json<Record<string, unknown>>(r),
    ),
};

