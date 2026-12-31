<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import AccountMenu from "./AccountMenu.vue";
import { can, cancelPending, docSynthetic, pendingCount, refreshDoc, saveNow, store, toggleSplit, type ViewName, clipboard, pasteItem, openDoc, openItem } from "../store";
import { api, type SearchHit } from "../api";

/** Single slim topbar (44 px) — v0.1.5: the permanent sub-bar is
 * removed, TipTap tools moved into a contextual BubbleMenu. */
const views: { id: ViewName; label: string }[] = [
  { id: "document", label: "Document" },
  { id: "grid", label: "Grid" },
  { id: "diagram", label: "Diagrams" },
];

const title = computed(() => store.boot?.project.name ?? "Tessagraph");

function pickDoc(e: Event): void {
  const id = (e.target as HTMLSelectElement).value;
  if (id && id !== store.docId) void openDoc(id);
}

// ---- + Item ▾ / + Section: creation actually wired -----------------
const createOpen = ref(false);
const sectionOpen = ref(false);
const newKind = ref("requirement");
const newTitle = ref("");
const newSection = ref("");

const kinds = computed(() => store.boot?.kinds ?? []);

async function submitCreate(): Promise<void> {
  const t = newTitle.value.trim();
  if (!t) {
    store.status = "Create: enter a title";
    return;
  }
  const project = store.projectId;
  try {
    const id = await api.createItem({ kind: newKind.value, title: t, doc: store.docId });
    if (project !== store.projectId) return;
    store.status = `Item created: ${id}`;
    newTitle.value = "";
    createOpen.value = false;
    await refreshDoc();
    store.selectedId = id;
  } catch (err) {
    store.status = `Cannot create: ${err instanceof Error ? err.message : String(err)}`;
  }
}

async function submitSection(): Promise<void> {
  const name = newSection.value.trim();
  if (!name) {
    store.status = "Section: enter a name";
    return;
  }
  const project = store.projectId;
  try {
    const id = await api.createSection(name, newKind.value, store.docId);
    if (project !== store.projectId) return;
    store.status = `Section "${name}" created (${id})`;
    newSection.value = "";
    sectionOpen.value = false;
    await refreshDoc();
  } catch (err) {
    store.status = `Cannot create section: ${err instanceof Error ? err.message : String(err)}`;
  }
}

// ---- Tantivy search: live dropdown (debounce 200 ms) ----------------
const q = ref("");
const hits = ref<SearchHit[]>([]);
const searchOpen = ref(false);
const searchBox = ref<HTMLElement | null>(null);
let timer: ReturnType<typeof setTimeout> | undefined;

// Only the answer to the last question is shown.
let searchRun = 0;

function onSearchInput(): void {
  if (timer) clearTimeout(timer);
  const run = ++searchRun;
  const project = store.projectId;
  const needle = q.value.trim();
  if (!needle) {
    hits.value = [];
    searchOpen.value = false;
    return;
  }
  timer = setTimeout(async () => {
    const rows = await api.search(needle).then((r) => r.rows ?? [], () => []);
    if (run !== searchRun || project !== store.projectId) return;
    hits.value = rows;
    searchOpen.value = true;
  }, 200);
}

function closeSearch(): void {
  if (timer) clearTimeout(timer);
  searchRun++;
  searchOpen.value = false;
  q.value = "";
  hits.value = [];
}

// The results belong to the project where they were found.
watch(() => store.projectId, closeSearch);

async function openHit(h: SearchHit): Promise<void> {
  closeSearch();
  store.view = "document";
  await openItem(h.id);
}

function onGlobalClick(e: MouseEvent): void {
  if (searchBox.value && !searchBox.value.contains(e.target as Node)) searchOpen.value = false;
  if (!(e.target as HTMLElement).closest?.(".relative")) store.dataMenuOpen = false;
  if (!(e.target as HTMLElement).closest?.(".createtools")) {
    createOpen.value = false;
    sectionOpen.value = false;
  }
}
onMounted(() => document.addEventListener("click", onGlobalClick));
onUnmounted(() => document.removeEventListener("click", onGlobalClick));

function openRedline(): void {
  store.dataMenuOpen = false;
  store.redlineOpen = true;
}

function openImport(): void {
  store.dataMenuOpen = false;
  store.importOpen = true;
}
</script>

<template>
  <header class="relative z-20 flex h-11 shrink-0 items-center gap-1.5 whitespace-nowrap border-b border-line bg-surface px-3">
    <button class="iconbtn" :class="{ 'bg-accent-soft text-accent': store.leftOpen }" title="Left panel" @click="store.leftOpen = !store.leftOpen">◧</button>
    <button class="iconbtn" :class="{ 'bg-accent-soft text-accent': store.rightOpen }" title="Right panel" @click="store.rightOpen = !store.rightOpen">◨</button>
    <button class="iconbtn" :class="{ 'bg-accent-soft text-accent': store.split.open }" title="Split View (Alt+S)" @click="toggleSplit()">◫</button>
    <span class="ml-1 min-w-0 truncate text-sm font-semibold tracking-tight" :title="title">{{ title }}</span>
    <select aria-label="Active document" class="ml-2 h-7 min-w-24 rounded border border-line bg-surface px-2 text-xs" :value="store.docId" @change="pickDoc">
      <option v-for="d in store.boot?.docs ?? []" :key="d.id" :value="d.id">{{ d.id }} — {{ d.title }}</option>
    </select>
    <nav class="ml-1 flex gap-1">
      <button
        v-for="v in views" :key="v.id"
        class="h-7 rounded px-3 text-xs"
        :class="store.view === v.id ? 'bg-accent text-white' : 'text-ink-soft hover:bg-accent-soft'"
        @click="store.view = v.id"
      >{{ v.label }}</button>
    </nav>

    <!-- Create: + Item ▾ (types menu + title) and + Section. -->
    <div class="createtools relative ml-1 flex items-center gap-1">
      <button v-if="!docSynthetic && can('author')" class="h-7 rounded px-2 text-xs text-accent hover:bg-accent-soft" @click.stop="createOpen = !createOpen; sectionOpen = false">+ Item ▾</button>
      <div v-if="createOpen" class="objmenu absolute left-0 top-9 z-30 w-64 rounded border border-line bg-surface p-3 shadow-lg">
        <button
        v-if="clipboard"
        class="paste-item h-7 rounded border border-line bg-surface px-2 text-xs text-ink-soft hover:bg-accent-soft"
        :title="'Paste copy of ' + clipboard.id"
        @click="pasteItem"
      >⧉ Paste</button>
      <label for="objkind" class="block text-xs text-ink-soft">Type</label>
        <select id="objkind" v-model="newKind" class="objkind mt-1 h-7 w-full rounded border border-line bg-surface px-2 text-xs">
          <option v-for="k in kinds" :key="k.kind" :value="k.kind">{{ k.label }}</option>
        </select>
        <label for="objtitle" class="mt-2 block text-xs text-ink-soft">Title</label>
        <input id="objtitle" v-model="newTitle" class="objtitle mt-1 h-7 w-full rounded border border-line bg-canvas px-2 text-xs outline-none focus:border-accent" placeholder="New item title" @keydown.enter="submitCreate" />
        <button class="objsubmit mt-2 w-full rounded bg-accent px-2 py-1.5 text-xs text-white" @click="submitCreate">Create item</button>
      </div>
      <button v-if="!docSynthetic && can('author')" class="h-7 rounded px-2 text-xs text-accent hover:bg-accent-soft" @click.stop="sectionOpen = !sectionOpen; createOpen = false">+ Section</button>
      <div v-if="sectionOpen" class="secmenu absolute left-0 top-9 z-30 w-64 rounded border border-line bg-surface p-3 shadow-lg">
        <label for="secname" class="block text-xs text-ink-soft">Section name</label>
        <input id="secname" v-model="newSection" class="secname mt-1 h-7 w-full rounded border border-line bg-canvas px-2 text-xs outline-none focus:border-accent" placeholder="e.g. 3. Detailed requirements" @keydown.enter="submitSection" />
        <button class="secsubmit mt-2 w-full rounded bg-accent px-2 py-1.5 text-xs text-white" @click="submitSection">Create section</button>
      </div>
    </div>

    <!-- Tantivy search: live results dropdown. -->
    <div ref="searchBox" class="relative ml-auto w-64 min-w-32">
      <input
        aria-label="Search (Tantivy)"
        class="searchq h-7 w-full rounded border border-line bg-canvas px-3 text-xs outline-none focus:border-accent"
        placeholder="Search… (Tantivy)"
        v-model="q"
        @input="onSearchInput"
        @focus="q.trim() && (searchOpen = true)"
        @keydown.escape="searchOpen = false"
      />
      <div v-if="searchOpen && hits.length > 0" class="searchdrop absolute right-0 top-9 z-40 max-h-80 w-[420px] overflow-auto rounded border border-line bg-surface py-1 shadow-xl">
        <button v-for="h in hits" :key="h.id" class="searchhit block w-full px-3 py-2 text-left text-xs hover:bg-accent-soft" @click="openHit(h)">
          <span class="font-medium text-accent">{{ h.id }}</span> — {{ h.title }}
          <span class="mt-0.5 block text-ink-soft">{{ h.snippet?.slice(0, 110) }}</span>
        </button>
      </div>
      <div v-else-if="searchOpen && q.trim() && hits.length === 0" class="searchdrop absolute right-0 top-9 z-40 w-72 rounded border border-line bg-surface px-3 py-2 text-xs text-ink-soft shadow-xl">
        No result for "{{ q.trim() }}"
      </div>
    </div>

    <button class="h-7 rounded px-3 text-xs text-white disabled:opacity-40" :class="pendingCount > 0 ? 'bg-accent' : 'bg-ink-soft'" :disabled="pendingCount === 0" @click="saveNow()">
      Save ({{ pendingCount }})
    </button>
    <button class="h-7 rounded px-2 text-xs text-ink-soft hover:bg-accent-soft" :disabled="pendingCount === 0" @click="cancelPending()">Cancel</button>
    <div class="relative">
      <button class="h-7 rounded px-3 text-xs hover:bg-accent-soft" @click.stop="store.dataMenuOpen = !store.dataMenuOpen">Data ▾</button>
      <div v-if="store.dataMenuOpen" class="absolute right-0 top-9 z-30 flex w-56 flex-col rounded border border-line bg-surface py-1 shadow-lg" style="box-shadow: 0 6px 18px rgba(0,0,0,.12)">
        <a class="menulink" :href="store.docId ? api.docPdfUrl(store.docId) : '#'" target="_blank">PDF Document</a>
        <a class="menulink" :href="store.docId ? api.diagramPdfUrl(store.docId, store.paper) : '#'" target="_blank">PDF Diagrams ({{ store.paper.toUpperCase() }})</a>
        <button class="menulink w-full text-left" @click="openRedline">PDF Redline…</button>
        <a class="menulink" :href="store.docId ? api.docXlsxUrl(store.docId) : '#'" download>Export Excel (.xlsx)</a>
        <button v-if="can('author')" class="menulink w-full text-left" @click="openImport">Import Excel (.xlsx)…</button>
      </div>
    </div>
    <AccountMenu />
  </header>
</template>
