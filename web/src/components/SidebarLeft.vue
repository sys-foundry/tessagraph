<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { administers, can, openAdmin, DOCS_SHOWN, addWorkspaceNode, allNodeDocs, doctreePaths, goToItem, loadCompare, moveDocToNode, openDoc, restoreFromTrash, showItems, store, trashDoc, type MainView } from "../store";
import { api, type BaselineRowDto } from "../api";
import WorkspaceNode from "./WorkspaceNode.vue";
import Icon from "./Icon.vue";
import TypeIcon from "./TypeIcon.vue";

/** Left menu: the four places, the documents in their folders, and the outline
 * of the one on screen. Versions and trash, less used, stay folded. */
type Place = "home" | "document" | "items" | "trace";
const place = computed<Place>(() => {
  if (store.view === "home" || store.view === "trace") return store.view;
  return store.view === "grid" && store.gridScope === "all" ? "items" : "document";
});
const PLACES = [
  { id: "home", label: "Home", icon: "home" },
  { id: "document", label: "Documents", icon: "doc" },
  { id: "items", label: "All items", icon: "list" },
  { id: "trace", label: "Traceability", icon: "link" },
] as const;

/** Over the text on a phone: it leaves once the choice is made. */
function leave(): void {
  if (window.innerWidth < 768) store.leftOpen = false;
}

function go(to: Place): void {
  leave();
  if (to === "items") return showItems();
  store.gridScope = "doc";
  store.view = to satisfies MainView;
}

function openText(id: string): void {
  leave();
  if (place.value !== "document") go("document");
  if (id !== store.docId) void openDoc(id);
}

const outline = computed(() => (place.value === "document" ? (store.doc?.sections ?? []) : []));

function goToSection(name: string): void {
  leave();
  store.view = "document";
  void nextTick(() => {
    const heading = [...document.querySelectorAll<HTMLElement>("main [data-section]")].find((h) => h.dataset.section === name);
    heading?.scrollIntoView({ block: "start" });
  });
}

const wsOpen = ref(true);
const baseOpen = ref(false);
const addingNode = ref(false);
const addingParent = ref("");
const newNodeName = ref("");
const newNodeInput = ref<HTMLInputElement | null>(null);
const newName = ref("");
const baselines = ref<BaselineRowDto[]>([]);
const trashOpen = ref(false);
const trashRows = ref<{ id: string; title: string; kind: string }[]>([]);

/** Document without a folder whose list of folders is filled. */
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

// The sidebar stays in place when the project changes: its lists do not.
watch(
  () => store.projectId,
  (id) => {
    baselines.value = [];
    trashRows.value = [];
    if (id) void Promise.all([reloadBaselines(), reloadTrash()]);
  },
  { immediate: true },
);
// A save, an import or the trash of another view may change them.
watch(
  () => store.doc,
  () => {
    if (store.projectId) void reloadTrash();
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

/** New folder; those inside another one are made from its own line. */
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
  store.status = `Folder "${name}" added`;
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
    store.status = `Comparison: ${name} → now`;
  } catch (err) {
    store.status = `Cannot compare: ${err instanceof Error ? err.message : String(err)}`;
  }
}

async function addBaseline(): Promise<void> {
  const name = newName.value.trim();
  if (!name) {
    store.status = "Baseline: give it a name";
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
  <aside class="oxyside flex w-[264px] shrink-0 flex-col border-r border-line bg-surface text-sm max-md:absolute max-md:inset-y-14 max-md:left-0 max-md:z-[15] max-md:shadow-xl">
    <nav aria-label="Main menu" class="flex shrink-0 flex-col gap-0.5 p-2">
      <button v-for="p in PLACES" :key="p.id" class="place flex h-10 items-center gap-3 rounded-md px-3 text-left hover:bg-accent-soft" :class="{ 'bg-accent-soft font-semibold text-accent': place === p.id }" :aria-current="place === p.id ? 'page' : undefined" @click="go(p.id)"><Icon :name="p.icon" /> {{ p.label }}</button>
    </nav>

    <div class="min-h-0 flex-1 overflow-auto border-t border-line px-2 py-2">
      <section v-if="outline.length" class="outline-nav mb-3" aria-label="Outline of the document">
        <p class="px-3 py-1 text-xs font-semibold text-ink-soft">In this document</p>
        <template v-for="s in outline" :key="s.name">
          <button v-if="s.name" class="outline-section block w-full rounded px-3 py-1 text-left hover:bg-accent-soft" @click="goToSection(s.name)">{{ s.name }}</button>
          <button v-for="i in s.items" :key="i.id" class="outline-item flex w-full items-start gap-2 rounded py-1 pl-4 pr-3 text-left text-[13px] text-ink-soft hover:bg-accent-soft" :class="{ 'text-accent font-medium': i.id === store.selectedId }" @click="leave(); goToItem(i.id)"><TypeIcon :kind="i.kind" class="mt-0.5" /> <span class="min-w-0">{{ i.title }}</span></button>
        </template>
      </section>

      <button class="sechead flex w-full items-center gap-1 rounded px-2 py-1 text-xs font-semibold text-ink-soft hover:bg-accent-soft" :aria-expanded="wsOpen" @click="wsOpen = !wsOpen"><Icon :name="wsOpen ? 'down' : 'right'" :size="14" /> Documents</button>
      <div v-show="wsOpen">
        <WorkspaceNode v-for="n in store.doctree.nodes" :key="n.id" :node="n" :depth="0" />
        <div v-for="d in unclassified.slice(0, shown)" :key="d.id" class="docline group relative flex items-center rounded hover:bg-accent-soft">
          <button class="docrow min-w-0 flex-1 truncate py-1.5 pl-3 pr-1 text-left" :class="{ 'font-medium text-accent': d.id === store.docId }" :title="d.id" @click="openText(d.id)">{{ d.title }}</button>
          <span v-if="can('author')" class="doctools">
            <select v-if="doctreePaths.length" class="docmove h-6 w-20 rounded border border-line bg-surface text-xs" :aria-label="'Move ' + d.title + ' to a folder'" title="Move to a folder" @pointerenter="moving = d.id" @focus="moving = d.id" @change="moveDoc(d.id, $event)">
              <option value="">Move to…</option>
              <template v-if="moving === d.id"><option v-for="p in doctreePaths" :key="p.id" :value="p.id">{{ p.label }}</option></template>
            </select>
            <button class="doctrash rounded p-1 text-ink-soft hover:text-warn" :aria-label="'Move ' + d.title + ' to the trash'" title="Move to the trash" @click="trashDocConfirm(d.id)"><Icon name="trash" :size="15" /></button>
          </span>
        </div>
        <button v-if="unclassified.length > shown" class="docmore px-3 py-1 text-accent" @click="shown += DOCS_SHOWN">{{ unclassified.length - shown }} more…</button>
        <input v-if="addingNode" ref="newNodeInput" v-model="newNodeName" aria-label="Folder name" class="folder-name field mt-1 h-8" placeholder="Folder name" @keydown.enter="createNode" @keydown.escape="addingNode = false" @blur="createNode" />
        <button v-else-if="can('author')" class="addfolder flex items-center gap-1 rounded px-3 py-1.5 text-accent hover:bg-accent-soft" data-testid="ws-add-space" @click="startNode('')"><Icon name="plus" :size="14" /> Folder</button>
      </div>

      <button class="sechead baselines mt-2 flex w-full items-center gap-1 rounded px-2 py-1 text-xs font-semibold text-ink-soft hover:bg-accent-soft" :aria-expanded="baseOpen" @click="baseOpen = !baseOpen"><Icon :name="baseOpen ? 'down' : 'right'" :size="14" /> Frozen versions (baselines)</button>
      <div v-show="baseOpen" class="px-1">
        <button v-for="b in baselines" :key="b.name" class="baseline-row block w-full truncate rounded px-2 py-1.5 text-left hover:bg-accent-soft" :title="'See what changed since ' + b.name" @click="activateCompare(b.name)">{{ b.name }}</button>
        <p v-if="baselines.length === 0" class="px-2 py-1 text-ink-soft">No version yet. Freeze one to compare with it later.</p>
        <div v-if="can('reviewer')" class="mt-1 flex items-center gap-1 px-1">
          <input v-model="newName" aria-label="Name of the version" class="baseline-name field h-8 min-w-0" placeholder="rev-a" @keydown.enter="addBaseline" />
          <button class="addbaseline btn h-8" @click="addBaseline">Freeze</button>
        </div>
      </div>

      <button class="sechead trashhead mt-2 flex w-full items-center gap-1 rounded px-2 py-1 text-xs font-semibold text-ink-soft hover:bg-accent-soft" :aria-expanded="trashOpen" @click="trashOpen = !trashOpen"><Icon :name="trashOpen ? 'down' : 'right'" :size="14" /> Trash{{ trashRows.length ? ` (${trashRows.length})` : "" }}</button>
      <div v-show="trashOpen">
        <div v-for="r in trashRows" :key="r.kind + r.id" class="flex items-center gap-1 px-3 py-1">
          <span class="min-w-0 flex-1 truncate text-ink-soft" :title="r.id">{{ r.title || r.id }}</span>
          <button v-if="can('author')" class="trashrestore rounded px-1 text-accent hover:bg-accent-soft" :aria-label="'Restore ' + r.id" @click="restoreRow(r.kind, r.id)">Restore</button>
        </div>
        <p v-if="trashRows.length === 0" class="px-3 py-1 text-ink-soft">The trash is empty.</p>
      </div>
    </div>

    <div v-if="administers()" class="shrink-0 border-t border-line p-2">
      <button class="openadmin flex h-10 w-full items-center gap-3 rounded-md px-3 text-left hover:bg-accent-soft" @click="openAdmin()"><Icon name="settings" /> Administration</button>
    </div>
  </aside>
</template>

<style scoped>
/* The actions of a line appear with the mouse or the keyboard. */
.doctools {
  display: flex;
  align-items: center;
  opacity: 0;
  width: 0;
  overflow: hidden;
}
.docline:hover .doctools,
.docline:focus-within .doctools {
  opacity: 1;
  width: auto;
}
</style>
