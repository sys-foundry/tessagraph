<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { can, clipboard, docSynthetic, openDoc, pasteItem, refreshDoc, store, toggleSplit, type ViewName } from "../store";
import { api } from "../api";
import Icon from "./Icon.vue";

/** What can be done with the document on screen: choose it, look at it in
 * another way, add to it, export it. */
const views: { id: ViewName; label: string }[] = [
  { id: "document", label: "Text" },
  { id: "grid", label: "Table" },
  { id: "diagram", label: "Diagram" },
];

/** The table of the whole project: no document to act on. */
const allItems = computed(() => store.view === "grid" && store.gridScope === "all");

function pickDoc(e: Event): void {
  const id = (e.target as HTMLSelectElement).value;
  if (id && id !== store.docId) void openDoc(id);
}

// ---- New item, new section ------------------------------------------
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

const bar = ref<HTMLElement | null>(null);

function closeMenus(): void {
  createOpen.value = false;
  sectionOpen.value = false;
  store.dataMenuOpen = false;
}
function onGlobalClick(e: MouseEvent): void {
  const menu = (e.target as HTMLElement).closest?.(".menuhost");
  if (!menu || !bar.value?.contains(menu)) closeMenus();
}
onMounted(() => document.addEventListener("click", onGlobalClick));
onUnmounted(() => document.removeEventListener("click", onGlobalClick));

function toggle(menu: "item" | "section" | "export"): void {
  const open = { item: createOpen.value, section: sectionOpen.value, export: store.dataMenuOpen }[menu];
  closeMenus();
  if (menu === "item") createOpen.value = !open;
  else if (menu === "section") sectionOpen.value = !open;
  else store.dataMenuOpen = !open;
}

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
  <div ref="bar" class="docbar relative z-10 flex shrink-0 flex-wrap items-center gap-2 border-b border-line bg-surface px-4 py-2" @keydown.escape="closeMenus">
    <select v-if="!allItems" aria-label="Active document" class="docselect field w-auto min-w-0 max-w-72 truncate" :value="store.docId" @change="pickDoc">
      <option v-for="d in store.boot?.docs ?? []" :key="d.id" :value="d.id">{{ d.title }}</option>
    </select>
    <strong v-else class="px-1 text-[15px]">All items</strong>
    <div v-if="!allItems" class="flex rounded-md border border-line p-0.5" role="group" aria-label="View">
      <button
        v-for="v in views" :key="v.id"
        class="h-8 rounded px-3 text-sm"
        :class="store.view === v.id ? 'bg-accent-soft font-medium text-accent' : 'text-ink-soft hover:bg-canvas'"
        :aria-pressed="store.view === v.id"
        @click="store.view = v.id"
      >{{ v.label }}</button>
    </div>

    <template v-if="can('author') && !docSynthetic && !allItems">
      <div class="menuhost relative">
        <button class="additem btn" :aria-expanded="createOpen" @click="toggle('item')"><Icon name="plus" :size="16" /> Item</button>
        <div v-if="createOpen" class="objmenu absolute left-0 top-11 z-30 flex w-72 flex-col gap-3 rounded-md border border-line bg-surface p-4 shadow-lg">
          <button v-if="clipboard" class="paste-item btn" :title="'Paste a copy of ' + clipboard.id" @click="pasteItem">Paste a copy of {{ clipboard.id }}</button>
          <label class="block text-sm">Type
            <select v-model="newKind" class="objkind field mt-1"><option v-for="k in kinds" :key="k.kind" :value="k.kind">{{ k.label }}</option></select>
          </label>
          <label class="block text-sm">Title
            <input v-model="newTitle" class="objtitle field mt-1" @keydown.enter="submitCreate" />
          </label>
          <button class="objsubmit btn btn-main" @click="submitCreate">Create the item</button>
        </div>
      </div>
      <div class="menuhost relative">
        <button class="addsection btn" :aria-expanded="sectionOpen" @click="toggle('section')"><Icon name="plus" :size="16" /> Section</button>
        <div v-if="sectionOpen" class="secmenu absolute left-0 top-11 z-30 flex w-72 flex-col gap-3 rounded-md border border-line bg-surface p-4 shadow-lg">
          <label class="block text-sm">Section name
            <input v-model="newSection" class="secname field mt-1" placeholder="3. Detailed requirements" @keydown.enter="submitSection" />
          </label>
          <button class="secsubmit btn btn-main" @click="submitSection">Create the section</button>
        </div>
      </div>
    </template>

    <span class="ml-auto" />
    <div v-if="!allItems" class="menuhost relative">
      <button class="exportmenu btn" :aria-expanded="store.dataMenuOpen" @click="toggle('export')">Export or import <Icon name="down" :size="16" /></button>
      <div v-if="store.dataMenuOpen" class="absolute right-0 top-11 z-30 w-64 rounded-md border border-line bg-surface py-1 shadow-lg">
        <a class="menulink" :href="api.docPdfUrl(store.docId)" target="_blank">Document as PDF</a>
        <a class="menulink" :href="api.diagramPdfUrl(store.docId, store.paper)" target="_blank">Diagram as PDF ({{ store.paper.toUpperCase() }})</a>
        <button class="menulink" @click="openRedline">Changes between two versions, as PDF…</button>
        <a class="menulink" :href="api.docXlsxUrl(store.docId)" download>Excel workbook</a>
        <button v-if="can('author')" class="menulink border-t border-line" @click="openImport">Import an Excel workbook…</button>
      </div>
    </div>
    <button class="splittoggle btn px-2 max-md:hidden" title="Split View (Alt+S)" aria-label="Two documents side by side" :aria-pressed="store.split.open" @click="toggleSplit()"><Icon name="split" /></button>
    <button v-if="!store.split.open" class="righttoggle btn px-2" title="Details of the item" aria-label="Details of the item" :aria-pressed="store.rightOpen" @click="store.rightOpen = !store.rightOpen"><Icon name="panel" /></button>
  </div>
</template>
