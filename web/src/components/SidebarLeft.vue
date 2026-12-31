<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { can, DOCS_SHOWN, addWorkspaceNode, allNodeDocs, doctreePaths, loadCompare, moveDocToNode, openDoc, loadProjects, store, switchProject, doSwitchProject, restoreFromTrash, trashDoc } from "../store";
import { api, type TraceCounts, type BaselineRowDto } from "../api";
import WorkspaceNode from "./WorkspaceNode.vue";
import { t } from "../i18n";
import { session } from "../session";

/** Creating and deleting projects belongs to the administrators of the server. */
const managesProjects = computed(() => !session.accounts || !!session.user?.server_admin);

/** Oxynote-style left sidebar — v0.1.8 "Workspaces": RECURSIVE tree of
 * workspaces (component WorkspaceNode, /api/doctree format `nodes`,
 * backward compatible with the legacy `folders`), moving a document to any
 * path of the tree, removal without loss; baseline click -> inline compare mode in the Document View
 * (v0.1.7). */
const wsOpen = ref(true);
const kindsOpen = ref(true);
const baseOpen = ref(true);
const addingNode = ref(false);
const addingParent = ref("");
const newNodeName = ref("");
const newNodeInput = ref<HTMLInputElement | null>(null);
const lastHover = ref("");
const newName = ref("");
const trace = ref<TraceCounts | null>(null);
const baselines = ref<BaselineRowDto[]>([]);
const trashOpen = ref(false);
const trashRows = ref<{ id: string; title: string; kind: string }[]>([]);

const projectName = computed(() => store.boot?.project?.name ?? "Project");
const kindCounts = computed(() => Object.entries(store.boot?.kind_counts ?? {}));
/** Unclassified document whose list of workspaces is filled. */
const moving = ref("");
const shown = ref(DOCS_SHOWN);
const unclassified = computed(() => {
  const ranked = allNodeDocs();
  return (store.boot?.docs ?? []).filter((d) => !ranked.has(d.id));
});

/** A loader whose last question alone is answered, in the project where it was
 * asked. Without an answer, the list stays as it is. */
function loader<T>(ask: () => Promise<T>, show: (answer: T) => void): () => Promise<void> {
  let last = 0;
  return async () => {
    const run = ++last;
    const project = store.projectId;
    const answer = await ask().catch(() => null);
    if (answer !== null && run === last && project === store.projectId) show(answer);
  };
}

const reloadBaselines = loader(api.baselines, (r) => (baselines.value = r.rows));
const reloadTrash = loader(api.trashList, (r) => (trashRows.value = r.items ?? []));
const reloadTrace = loader(api.trace, (r) => (trace.value = r));

// The sidebar stays in place when the project changes: its lists do not.
watch(
  () => store.projectId,
  (id) => {
    trace.value = null;
    baselines.value = [];
    trashRows.value = [];
    if (id) void Promise.all([reloadTrace(), reloadBaselines(), reloadTrash()]);
  },
  { immediate: true },
);
// A save, an import or the trash of another view may change them.
watch(
  () => store.doc,
  () => {
    if (store.projectId) void Promise.all([reloadTrace(), reloadTrash()]);
  },
);

/** Restore from the sidebar (items and documents). */
function restoreRow(kind: string, id: string): void {
  if (kind === "item" || kind === "doc") void restoreTrash(kind, id);
  else store.status = `Restore of ${kind}/${id}: use the API (not exposed in the UI)`;
}

async function restoreTrash(kind: "item" | "doc", id: string): Promise<void> {
  try {
    await restoreFromTrash(kind, id);
    await reloadTrash();
  } catch (err) {
    store.status = `Cannot restore: ${err instanceof Error ? err.message : String(err)}`;
  }
}

/** v0.1.20 — trash a document, with confirmation. */
function trashDocConfirm(id: string): void {
  if (window.confirm(`Move document ${id} to trash? (it can be restored)`)) {
    void trashDoc(id).then(reloadTrash);
  }
}

/** v0.1.20 — project deletion (multi mode): reversible rename. */
async function deleteProject(): Promise<void> {
  const id = store.projectId;
  const msg = `Delete project "${id}"?\n\nThe directory will be renamed ${id}.deleted-… in the projects folder (manual recovery possible).`;
  if (!window.confirm(msg)) return;
  try {
    await api.deleteProject(id);
    store.status = `Project "${id}" deleted`;
    const rest = store.projects.filter((p) => p.id !== id);
    if (rest[0]) await doSwitchProject(rest[0].id);
  } catch (err) {
    store.status = `Cannot delete: ${err instanceof Error ? err.message : String(err)}`;
  }
}

/** v0.1.20 — "New blank project": direct creation (POST /api/projects)
 * then immediate switch — the shortest path to start a project. */
async function createBlankProject(): Promise<void> {
  const id = (window.prompt("New project id (slug, e.g. demo2)") ?? "").trim();
  if (!id) return;
  const name = (window.prompt("Project display name", id) ?? "").trim() || id;
  try {
    await api.createProject(id, name);
    await loadProjects();
    switchProject(id);
  } catch (err) {
    store.status = `Cannot create: ${err instanceof Error ? err.message : String(err)}`;
  }
}

function filterKind(kind: string): void {
  store.kindFilter = kind;
  store.gridScope = "all"; // v0.1.7: a kind is cross-cutting -> all items
  store.view = "grid";
}

/** + Workspace (root) or + Folder (inside the hovered workspace, root otherwise). */
function startNode(parentId: string): void {
  addingParent.value = parentId;
  addingNode.value = true;
  void nextTick(() => newNodeInput.value?.focus());
}

async function createNode(): Promise<void> {
  // Enter closes the field, which then loses the focus: once is enough.
  if (!addingNode.value) return;
  const name = newNodeName.value.trim();
  addingNode.value = false;
  if (!name) return;
  // On failure the name is kept for another try, and the status says why.
  if (!(await addWorkspaceNode(addingParent.value, name))) return;
  store.status = `Workspace "${name}" added`;
  newNodeName.value = "";
}

/** Moves a document (select -> any path of the tree). */
async function moveDoc(docId: string, ev: Event): Promise<void> {
  const select = ev.target as HTMLSelectElement;
  const target = select.value;
  if (!(await moveDocToNode(docId, target))) {
    select.value = "";
    return;
  }
  store.status = target
    ? `${docId} moved to "${doctreePaths.value.find((p) => p.id === target)?.label ?? target}"`
    : `${docId} moved out to "Unclassified"`;
}

/** v0.1.7 — baseline click -> inline compare mode (baseline -> worktree). */
async function activateCompare(name: string): Promise<void> {
  try {
    await loadCompare(name);
    store.view = "document";
    store.status = `Comparison: ${name} → worktree`;
  } catch (err) {
    store.status = `Cannot compare: ${err instanceof Error ? err.message : String(err)}`;
  }
}

async function addBaseline(): Promise<void> {
  const name = newName.value.trim();
  if (!name) {
    store.status = "Baseline: enter a name";
    return;
  }
  try {
    await api.createBaseline(name);
    newName.value = "";
    store.status = `Baseline "${name}" created`;
    await reloadBaselines();
  } catch (err) {
    store.status = `Cannot create the baseline: ${err instanceof Error ? err.message : String(err)}`;
  }
}
</script>

<template>
  <aside class="oxyside flex w-[250px] shrink-0 flex-col border-r border-line bg-canvas text-sm">
    <!-- Project / Workspace header -->
    <div class="sidehead shrink-0 border-b border-line px-4 py-3">
      <!-- v0.1.11 — project selector + creation (multi mode) -->
      <select
        aria-label="Active project"
        class="projectselect mb-1 w-full rounded border border-line bg-surface px-2 py-1 text-[13px] font-semibold"
        :value="(store.projectGuard, store.projectId)"
        @change="switchProject(($event.target as HTMLSelectElement).value)"
      >
        <option v-for="p in store.projects" :key="p.id" :value="p.id">{{ p.name }}</option>
      </select>
      <button
        v-if="store.multiProjectMode && managesProjects"
        class="newproject mb-1 w-full rounded border border-line bg-surface px-2 py-1 text-[11px] text-ink-soft hover:bg-accent-soft"
        @click="store.projectModalOpen = true"
      >{{ t('New project') }}</button>
      <button
        v-if="store.multiProjectMode && managesProjects"
        class="newprojectblank mb-1 w-full rounded border border-line bg-surface px-2 py-1 text-[11px] text-ink-soft hover:bg-accent-soft"
        data-testid="project-new-blank"
        @click="createBlankProject"
      >{{ t('New blank project') }}</button>
      <button
        v-if="store.multiProjectMode && managesProjects"
        class="delproject mb-1 w-full rounded border border-line bg-surface px-2 py-1 text-[11px] text-red-500 hover:bg-accent-soft"
        @click="deleteProject"
      >{{ t('Delete project') }}</button>
      <p class="sideproject truncate text-[13px] font-semibold">{{ projectName }}</p>
      <button
        class="kbd-ctrl mt-1 flex w-full items-center justify-between rounded px-2 py-1 text-[11px] text-ink-soft hover:bg-accent-soft"
        @click="store.searchOpen = true"
      >
        <span>{{ t('Search…') }}</span>
        <span class="font-mono">Ctrl+K</span>
      </button>
    </div>

    <div class="min-h-0 flex-1 overflow-auto px-2 py-2">
      <!-- v0.1.8 — Workspaces (recursive /api/doctree tree) -->
      <button class="sechead flex w-full items-center gap-1 rounded px-2 py-1 text-[11px] font-semibold uppercase tracking-wide text-ink-soft hover:bg-accent-soft" @click="wsOpen = !wsOpen">
        <span>{{ wsOpen ? "▾" : "▸" }}</span> Workspaces
      </button>
      <div v-show="wsOpen">
        <WorkspaceNode
          v-for="n in store.doctree.nodes"
          :key="n.id"
          :node="n"
          :depth="0"
          @hovered="lastHover = $event"
        />
        <p v-if="store.doctree.nodes.length === 0" class="pl-4 text-[11px] text-ink-soft">no workspace</p>
        <div v-if="addingNode" class="ml-4 flex items-center gap-1">
          <input
            v-model="newNodeName"
            ref="newNodeInput"
            aria-label="Workspace name"
            class="folder-name h-6 min-w-0 flex-1 rounded border border-line bg-surface px-2 text-xs outline-none focus:border-accent"
            placeholder="name"
            @keydown.enter="createNode"
            @keydown.escape="addingNode = false"
            @blur="createNode"
          />
        </div>
        <div v-else-if="can('author')" class="flex items-center gap-1">
          <button class="addfolder ml-4 rounded px-2 py-0.5 text-[11px] text-accent hover:bg-accent-soft" data-testid="ws-add-space" @click="startNode('')">+ Workspace</button>
          <button
            class="addfolder rounded px-2 py-0.5 text-[11px] text-accent hover:bg-accent-soft"
            data-testid="ws-add-folder"
            :title="lastHover ? 'Sub-workspace in ' + (doctreePaths.find((p) => p.id === lastHover)?.label ?? lastHover) : 'Workspace at root (hover a workspace to nest it)'"
            @click="startNode(lastHover)"
          >+ Folder</button>
        </div>
        <!-- Unclassified documents, below workspaces -->
        <p class="mt-2 pl-2 text-[11px] font-semibold uppercase tracking-wide text-ink-soft">Unclassified</p>
        <div v-for="d in unclassified.slice(0, shown)" :key="d.id" class="group flex items-center">
          <button
            class="docrow min-w-0 flex-1 truncate rounded py-0.5 pl-4 pr-1 text-left text-xs hover:bg-accent-soft"
            :class="{ 'bg-accent-soft font-medium text-accent': d.id === store.docId }"
            @click="openDoc(d.id)"
          >{{ d.id }} · {{ d.title }}</button>
          <select v-if="can('author')" class="docmove mr-1 h-5 w-20 shrink-0 rounded border border-line bg-surface text-[10px] text-ink-soft" aria-label="Move the document" :title="'Move ' + d.id" @click.stop @pointerenter="moving = d.id" @focus="moving = d.id" @change="moveDoc(d.id, $event)">
            <option value="">→ Unclassified</option>
            <template v-if="moving === d.id">
              <option v-for="p in doctreePaths" :key="p.id" :value="p.id">→ {{ p.label }}</option>
            </template>
          </select>
          <button
            v-if="can('author')"
            class="doctrash mr-1 h-5 shrink-0 rounded px-1 text-[11px] text-ink-soft hover:bg-accent-soft"
            :title="'Move ' + d.id + ' to trash'"
            @click.stop="trashDocConfirm(d.id)"
          >🗑</button>
        </div>
        <button v-if="unclassified.length > shown" class="docmore pl-4 text-[11px] text-accent" @click="shown += DOCS_SHOWN">{{ unclassified.length - shown }} more…</button>
        <p v-if="unclassified.length === 0" class="pl-4 text-[11px] text-ink-soft">all filed</p>
      </div>

      <!-- Artefacts (collapsible) — click -> filtered Grid View (all items) -->
      <button class="sechead mt-2 flex w-full items-center gap-1 rounded px-2 py-1 text-[11px] font-semibold uppercase tracking-wide text-ink-soft hover:bg-accent-soft" @click="kindsOpen = !kindsOpen">
        <span>{{ kindsOpen ? "▾" : "▸" }}</span> Artefacts
      </button>
      <div v-show="kindsOpen">
        <button v-for="[kind, n] in kindCounts" :key="kind" class="kindrow flex w-full items-center rounded px-4 py-0.5 text-left text-[13px] hover:bg-accent-soft" @click="filterKind(kind)">
          <span class="truncate">{{ kind }}</span>
          <span class="kindcount ml-auto text-xs text-ink-soft">{{ n }}</span>
        </button>
        <p class="pl-4 text-[11px] text-ink-soft">Click: filtered grid.</p>
      </div>
    </div>

    <!-- v0.1.20 — Trash (reversible removal of items) -->
    <button class="sechead flex w-full items-center gap-1 rounded px-2 py-1 text-[11px] font-semibold uppercase tracking-wide text-ink-soft hover:bg-accent-soft" @click="trashOpen = !trashOpen">
      <span>{{ trashOpen ? "▾" : "▸" }}</span> Trash
    </button>
    <div v-show="trashOpen" class="ml-1">
      <div v-for="t in trashRows" :key="t.id" class="flex items-center">
        <span class="min-w-0 flex-1 truncate px-4 text-xs text-ink-soft">{{ t.id }} · {{ t.title }}</span>
        <button v-if="can('author')" class="trashrestore mr-2 rounded px-1 text-[11px] text-accent hover:bg-accent-soft" :title="'Restore ' + t.id" @click="restoreRow(t.kind, t.id)">↩</button>
      </div>
      <p v-if="trashRows.length === 0" class="pl-4 text-[11px] text-ink-soft">trash empty</p>
    </div>

    <!-- Baselines & Traceability (collapsible, bottom) -->
    <div class="shrink-0 border-t border-line px-2 py-2">
      <button class="sechead flex w-full items-center gap-1 rounded px-2 py-1 text-[11px] font-semibold uppercase tracking-wide text-ink-soft hover:bg-accent-soft" @click="baseOpen = !baseOpen">
        <span>{{ baseOpen ? "▾" : "▸" }}</span> Baselines &amp; Traceability
      </button>
      <div v-show="baseOpen" class="ml-1">
        <!-- v0.1.7: baseline click -> inline compare in the Document View -->
        <button
          v-for="b in baselines" :key="b.name"
          class="baseline-row block w-full truncate rounded px-2 py-0.5 text-left text-xs text-ink-soft hover:bg-accent-soft"
          :title="'Compare ' + b.name + ' → worktree'"
          @click="activateCompare(b.name)"
        >◇ {{ b.name }}</button>
        <p v-if="baselines.length === 0" class="px-2 text-xs text-ink-soft">none</p>
        <div v-if="can('reviewer')" class="flex items-center gap-1 px-1">
          <input v-model="newName" aria-label="Baseline name" class="baseline-name h-6 min-w-0 flex-1 rounded border border-line bg-surface px-2 text-xs outline-none focus:border-accent" placeholder="name (e.g. rev-a)" @keydown.enter="addBaseline" />
          <button class="subbtn shrink-0 text-accent" @click="addBaseline">+ Baseline</button>
        </div>
        <p v-if="trace" class="trace-sum mt-1 flex flex-wrap items-center gap-1 px-2 text-[11px] text-ink-soft">
          <span class="trace-badge rounded bg-accent-soft px-1.5">cycles: {{ trace.cycles }}</span>
          <span class="trace-badge rounded bg-accent-soft px-1.5">orphans: {{ trace.orphans }}</span>
        </p>
      </div>
    </div>
  </aside>
</template>
