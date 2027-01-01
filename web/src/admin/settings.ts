/** The settings of a project: what the server holds, what the administration
 * is changing, and the difference in words. Nothing is written before
 * `apply`. */
import { computed, reactive } from "vue";
import { api, base, type AttrDef, type DocTypesDto, type SchemaDto, type SettingsDto, type Transitions } from "../api";
import { humanise, kindLabel } from "../labels";
import { loadProjects, refreshAll, store } from "../store";

/** The part that can be changed. */
export interface Draft {
  name: string;
  accent: string;
  schema: Pick<SchemaDto, "types" | "links" | "branding">;
  workflow: Transitions;
  /** Rules of the types that do not follow the common ones. */
  own: Record<string, Transitions>;
  /** Document -> PDF template. */
  templates: Record<string, string>;
}

interface AdminState {
  info: SettingsDto | null;
  counts: Record<string, number>;
  doctypes: DocTypesDto;
  former: Draft | null;
  draft: Draft | null;
  error: string;
  busy: boolean;
  applied: boolean;
}

export const admin = reactive<AdminState>({
  info: null,
  counts: {},
  doctypes: { types: [], templates: [] },
  former: null,
  draft: null,
  error: "",
  busy: false,
  applied: false,
});

const copy = <T>(value: T): T => JSON.parse(JSON.stringify(value)) as T;
const same = (a: unknown, b: unknown): boolean => JSON.stringify(a) === JSON.stringify(b);
const messageOf = (err: unknown): string => (err instanceof Error ? err.message.replace(/^HTTP \d+: /, "") : String(err));

async function read(): Promise<Pick<AdminState, "info" | "counts" | "doctypes"> & { draft: Draft }> {
  const docs = (store.boot?.docs ?? []).filter((d) => !d.synthetic);
  const [info, schema, workflow, doctypes, specs] = await Promise.all([
    api.settings(),
    api.schema(),
    api.workflow(),
    api.doctypes(),
    Promise.all(docs.map((d) => api.docspec(d.id))),
  ]);
  const own = Object.entries(workflow.types).filter(([, t]) => t.own);
  return {
    info,
    counts: schema.counts,
    doctypes,
    draft: {
      name: info.name,
      accent: info.accent,
      schema: { types: schema.types, links: schema.links, branding: schema.branding },
      workflow: workflow.default,
      own: Object.fromEntries(own.map(([kind, t]) => [kind, t.map])),
      templates: Object.fromEntries(docs.map((d, i) => [d.id, String((specs[i]?.spec as { template?: string } | undefined)?.template ?? "")])),
    },
  };
}

let loads = 0;

export async function loadSettings(): Promise<void> {
  const project = store.projectId;
  // A slow answer to an earlier call would replace what is typed since.
  const mine = ++loads;
  admin.error = "";
  try {
    const { draft, ...rest } = await read();
    if (mine !== loads || project !== store.projectId) return;
    Object.assign(admin, rest, { former: draft, draft: copy(draft) });
  } catch (err) {
    if (mine === loads) admin.error = `The settings cannot be read: ${messageOf(err)}`;
  }
}

export function cancelSettings(): void {
  admin.draft = admin.former && copy(admin.former);
  // After a refusal, what the server holds may be something else.
  if (admin.error) void loadSettings();
}

/** What the draft changes, one sentence for each. */
export function differences(former: Draft, draft: Draft): string[] {
  const out: string[] = [];
  if (draft.name !== former.name) out.push(`Project renamed “${draft.name.trim()}”`);
  if (draft.accent !== former.accent) out.push(`Main colour: ${draft.accent}`);
  for (const t of draft.schema.types) {
    const was = former.schema.types.find((x) => x.id === t.id);
    if (!was) {
      out.push(`New type “${t.label}”`);
      continue;
    }
    if (t.label !== was.label) out.push(`Type “${was.label}” renamed “${t.label}”`);
    if ((t.icon ?? "") !== (was.icon ?? "")) out.push(`${t.label}: ${t.icon ? `icon “${t.icon}”` : "usual icon"}`);
    for (const a of t.attrs) {
      const before = was.attrs.find((x) => x.id === a.id);
      if (!before) out.push(`${t.label}: new field “${a.label}”`);
      else if (a.label !== before.label) out.push(`${t.label}: “${before.label}” renamed “${a.label}”`);
      if (a.required !== (before?.required ?? false)) out.push(`${t.label}: “${a.label}” ${a.required ? "required" : "optional"}`);
    }
  }
  for (const l of draft.schema.links) {
    const was = former.schema.links.find((x) => x.id === l.id);
    if (!was) out.push(`New link “${l.label}”`);
    else if (!same(l, was)) out.push(`Link “${was.label}” changed`);
  }
  if (!same(draft.schema.branding, former.schema.branding)) out.push("PDF layout changed");
  const moves = (label: string, a: Transitions, b: Transitions): void => {
    for (const from of new Set([...Object.keys(a), ...Object.keys(b)])) {
      for (const to of b[from] ?? []) if (!a[from]?.includes(to)) out.push(`${label}${humanise(from)} to ${humanise(to)} allowed`);
      for (const to of a[from] ?? []) if (!b[from]?.includes(to)) out.push(`${label}${humanise(from)} to ${humanise(to)} no longer allowed`);
    }
  };
  moves("", former.workflow, draft.workflow);
  for (const kind of new Set([...Object.keys(former.own), ...Object.keys(draft.own)])) {
    const [a, b] = [former.own[kind], draft.own[kind]];
    if (!a) out.push(`${kindLabel(kind)}: its own life cycle`);
    if (!b) out.push(`${kindLabel(kind)}: follows the common life cycle`);
    else moves(`${kindLabel(kind)}: `, a ?? former.workflow, b);
  }
  for (const [doc, template] of Object.entries(draft.templates))
    if (template !== former.templates[doc]) out.push(`${doc}: PDF template “${template}”`);
  return out;
}

export const changes = computed<string[]>(() => (admin.former && admin.draft ? differences(admin.former, admin.draft) : []));

/** Why the draft cannot be applied as it is; empty when it can. */
export const refusal = computed<string>(() => {
  const d = admin.draft;
  if (!d) return "";
  if (!d.name.trim()) return "The project needs a name.";
  if (d.schema.types.some((t) => !t.label.trim())) return "Every type needs a name.";
  if (d.schema.types.some((t) => t.attrs.some((a) => !a.label.trim()))) return "Every field needs a name.";
  if (d.schema.links.some((l) => !l.label.trim())) return "Every link needs a name.";
  const stuck = Object.entries(d.own).find(([, map]) => Object.values(map).some((to) => to.length === 0));
  if (stuck) return `${kindLabel(stuck[0])}: every status needs a way out.`;
  return "";
});

/** Writes what changed, in the project that was open when it started. What
 * others changed meanwhile is never overwritten: the settings are read again
 * first. */
export async function applySettings(): Promise<void> {
  const { former, draft } = admin;
  if (!former || !draft || admin.busy || refusal.value) return;
  const project = store.projectId;
  const from = base();
  const written: (keyof Draft)[] = [];
  const docs: string[] = [];
  let done = false;
  admin.busy = true;
  admin.error = "";
  try {
    if (!same((await read()).draft, former)) {
      admin.error = "Someone else changed the settings since you opened them. Cancel to see theirs, then make your changes again.";
      return;
    }
    if (!same(draft.schema, former.schema)) {
      await api.putSchema(draft.schema, from);
      written.push("schema");
    }
    if (!same([draft.workflow, draft.own], [former.workflow, former.own])) {
      const back = Object.keys(former.own).filter((k) => !draft.own[k]);
      await api.putWorkflow({ default: draft.workflow, types: { ...draft.own, ...Object.fromEntries(back.map((k) => [k, null])) } }, from);
      written.push("workflow", "own");
    }
    for (const [doc, template] of Object.entries(draft.templates)) {
      if (template === former.templates[doc]) continue;
      await api.putDocspec(doc, { id: doc, template }, from);
      docs.push(doc);
    }
    if (draft.name !== former.name || draft.accent !== former.accent) {
      await api.putSettings({ name: draft.name.trim(), accent: draft.accent }, from);
      written.push("name", "accent");
    }
    done = true;
    if (project !== store.projectId) return;
    await Promise.all([refreshAll(), loadProjects()]);
    await loadSettings();
    admin.applied = true;
  } catch (err) {
    if (project !== store.projectId) return;
    // The parts already written are taken as the server holds them. The others
    // keep their starting point, so that a second try still sees what someone
    // else changed.
    const now = (await read().catch(() => null))?.draft;
    if (project !== store.projectId) return;
    for (const side of now ? [former, draft] : []) {
      Object.assign(side, copy(Object.fromEntries(written.map((part) => [part, now?.[part]]))));
      for (const doc of docs) side.templates[doc] = now?.templates[doc] ?? "";
    }
    admin.error = done
      ? `Everything was saved, but the page could not be updated: ${messageOf(err)}`
      : `Not everything was saved: ${messageOf(err)}`;
  } finally {
    admin.busy = false;
  }
}

/** Identifier made from a name: `Safety goal` -> `safety_goal`. */
export function idFrom(label: string, taken: string[]): string {
  const plain = label.normalize("NFD").toLowerCase();
  const base = plain.replace(/[\u0300-\u036f]/g, "").replace(/[^a-z0-9]+/g, "_").replace(/^_|_$/g, "") || "item";
  let id = base;
  for (let n = 2; taken.includes(id); n++) id = `${base}_${n}`;
  return id;
}

export function newAttr(label: string, type: AttrDef["type"], options: string[], taken: string[]): AttrDef {
  return { id: idFrom(label, taken), label, type, options, target: "", required: false, default: "", help: "", column: false };
}
