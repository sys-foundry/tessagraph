<script setup lang="ts">
import { computed, onMounted, ref, watch, type Component } from "vue";
import { store } from "../store";
import { count } from "../labels";
import { admin, applySettings, cancelSettings, changes, loadSettings, refusal } from "./settings";
import Icon from "../components/Icon.vue";
import GeneralPage from "./GeneralPage.vue";
import TypesPage from "./TypesPage.vue";
import LifecyclePage from "./LifecyclePage.vue";
import LinksPage from "./LinksPage.vue";
import DocumentsPage from "./DocumentsPage.vue";
import ProjectsPage from "./ProjectsPage.vue";
import ServerPage from "./ServerPage.vue";

/** `words`: what someone may look for, besides the title. */
interface Page {
  id: string;
  label: string;
  about: string;
  words: string;
  page: Component;
}
const PAGES: Page[] = [
  { id: "general", label: "General", about: "The name and the colour that everyone sees.", words: "name project colour color theme appearance", page: GeneralPage },
  { id: "types", label: "Item types", about: "What can be created in a document, and what has to be filled in.", words: "requirement test risk field attribute required prefix number", page: TypesPage },
  { id: "lifecycle", label: "Life cycle", about: "The statuses of an item, and the changes allowed from one to another.", words: "status workflow transition draft review approved", page: LifecyclePage },
  { id: "links", label: "Links", about: "The relations that can be made between two items.", words: "relation traceability verified covers", page: LinksPage },
  { id: "documents", label: "Documents and PDF", about: "The template of each document, and what is printed on every page.", words: "template header footer paper logo export print banner", page: DocumentsPage },
  { id: "projects", label: "Projects", about: "The projects of this server.", words: "create delete new", page: ProjectsPage },
  { id: "server", label: "Server", about: "What is running, and what to back up.", words: "version backup save git", page: ServerPage },
];

const current = ref("general");
const q = ref("");
const found = computed(() => {
  const needle = q.value.trim().toLowerCase();
  return PAGES.filter((p) => (p.id !== "projects" || store.multiProjectMode) && `${p.label} ${p.about} ${p.words}`.toLowerCase().includes(needle));
});
const page = computed(() => PAGES.find((p) => p.id === current.value) ?? PAGES[0]!);

onMounted(() => {
  admin.applied = false;
  // Nothing to type in before the settings are read: they would replace it.
  admin.draft = admin.former = null;
  void loadSettings();
});
watch(() => store.projectId, () => void loadSettings());
watch(changes, (list) => list.length && (admin.applied = false));

function leave(): void {
  if (admin.busy) return;
  if (changes.value.length && !window.confirm(`Leave without applying ${count(changes.value.length, "change")}?`)) return;
  store.adminOpen = false;
}
</script>

<template>
  <div class="adminconsole flex h-full flex-col" @keydown.escape="leave">
    <header class="flex h-14 shrink-0 items-center gap-3 border-b border-line bg-surface px-4">
      <img src="../favicon.svg" alt="" width="28" height="28" />
      <strong class="truncate text-[15px]">Administration <span class="font-normal text-ink-soft">{{ store.boot?.project.name }}</span></strong>
      <button class="leaveadmin btn ml-auto" :disabled="admin.busy" @click="leave">Back to the documents</button>
    </header>
    <div class="flex min-h-0 flex-1 max-md:flex-col">
      <nav aria-label="Settings" class="flex shrink-0 flex-col gap-0.5 overflow-auto border-r border-line bg-surface p-2 text-sm md:w-[264px]">
        <input v-model="q" type="search" class="adminsearch field mb-2 shrink-0" aria-label="Find a setting" placeholder="Find a setting" />
        <button v-for="p in found" :key="p.id" class="adminpage h-10 shrink-0 rounded-md px-3 text-left hover:bg-accent-soft" :class="{ 'bg-accent-soft font-semibold text-accent': p.id === current }" :aria-current="p.id === current ? 'page' : undefined" @click="current = p.id">{{ p.label }}</button>
        <p v-if="!found.length" class="px-3 py-2 text-ink-soft">No setting has this name.</p>
      </nav>
      <main class="min-w-0 flex-1 overflow-auto px-6 py-8 md:px-9">
        <div class="flex max-w-4xl flex-col gap-5">
          <div>
            <h1 class="text-2xl font-semibold">{{ page.label }}</h1>
            <p class="mt-1 text-ink-soft">{{ page.about }}</p>
          </div>
          <component :is="page.page" v-if="admin.draft && admin.former" />
          <p v-else-if="!admin.error" class="text-ink-soft">Loading…</p>
          <p v-else role="alert" class="text-warn">{{ admin.error }}</p>
        </div>
      </main>
    </div>
    <div v-if="changes.length" class="applybar flex shrink-0 flex-wrap items-center gap-3 border-t border-line bg-surface px-5 py-3" role="status">
      <div class="min-w-0 flex-1 basis-80">
        <strong>{{ count(changes.length, "change") }} to apply</strong>
        <p class="max-h-20 overflow-auto text-sm text-ink-soft">{{ changes.join(" · ") }}</p>
        <p v-if="refusal || admin.error" class="refusal text-sm text-warn">{{ refusal || admin.error }}</p>
      </div>
      <button class="canceladmin btn" :disabled="admin.busy" @click="cancelSettings">Cancel</button>
      <button class="applyadmin btn btn-main" :disabled="admin.busy || !!refusal" @click="applySettings">{{ admin.busy ? "Saving…" : "Apply" }}</button>
    </div>
    <p v-else-if="admin.applied" class="applied flex shrink-0 items-center gap-2 border-t border-line bg-surface px-5 py-3 text-sm" role="status">Applied, and written in the files of the project. Commit them with git to keep the history. <button class="btn ml-auto h-8 px-2" aria-label="Close this message" @click="admin.applied = false"><Icon name="close" :size="16" /></button></p>
  </div>
</template>
