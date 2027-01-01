<script setup lang="ts">
import { computed, onMounted, ref, watch, type Component } from "vue";
import { boot, can, store } from "../store";
import { session } from "../session";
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
import PeoplePage from "./PeoplePage.vue";
import RolesPage from "./RolesPage.vue";
import JournalPage from "./JournalPage.vue";
import TokensPage from "./TokensPage.vue";

/** `words`: what someone may look for, besides the title. `open`: who sees the
 * page; the server checks it again. */
interface Page {
  id: string;
  label: string;
  about: string;
  words: string;
  page: Component;
  open: () => boolean;
  /** It shows the settings of the project, read first. */
  settings?: boolean;
}
const ofProject = (): boolean => store.projectId !== "" && can("admin");
const ofServer = (): boolean => !session.accounts || !!session.user?.server_admin;
const withAccounts = (): boolean => session.accounts && ofServer();
const PAGES: Page[] = [
  { id: "general", label: "General", about: "The name and the colour that everyone sees.", words: "name project colour color theme appearance", page: GeneralPage, open: ofProject, settings: true },
  { id: "types", label: "Item types", about: "What can be created in a document, and what has to be filled in.", words: "icon symbol requirement test risk field attribute required prefix number", page: TypesPage, open: ofProject, settings: true },
  { id: "lifecycle", label: "Life cycle", about: "The statuses of an item, and the changes allowed from one to another.", words: "status workflow transition draft review approved", page: LifecyclePage, open: ofProject, settings: true },
  { id: "links", label: "Links", about: "The relations that can be made between two items.", words: "relation traceability verified covers", page: LinksPage, open: ofProject, settings: true },
  { id: "documents", label: "Documents and PDF", about: "The template of each document, and what is printed on every page.", words: "template header footer paper logo export print banner", page: DocumentsPage, open: ofProject, settings: true },
  { id: "projects", label: "Projects", about: "The projects of this server.", words: "create delete new", page: ProjectsPage, open: () => store.multiProjectMode && ofServer() },
  { id: "people", label: "People", about: "Who can sign in to this server. Changes apply at once.", words: "user account login password invite block administrator", page: PeoplePage, open: withAccounts },
  { id: "roles", label: "Roles", about: "What each person may do in a project. Changes apply at once.", words: "right permission access group reader author reviewer grant", page: RolesPage, open: () => session.accounts && (ofServer() || store.projects.some((p) => p.role === "admin")) },
  { id: "journal", label: "Journal", about: "Who did what, and when. Nobody can remove an entry here.", words: "audit log history trace csv verify", page: JournalPage, open: withAccounts },
  { id: "tokens", label: "My access tokens", about: "For the scripts that read or write in your name.", words: "api key script token", page: TokensPage, open: () => session.accounts && store.projects.length > 0 },
  { id: "server", label: "Server", about: "What is running, and what to back up.", words: "version backup save git", page: ServerPage, open: ofProject, settings: true },
];

const q = ref("");
const found = computed(() => {
  const needle = q.value.trim().toLowerCase();
  return PAGES.filter((p) => p.open() && `${p.label} ${p.about} ${p.words}`.toLowerCase().includes(needle));
});
const page = computed(() => PAGES.find((p) => p.id === store.adminPage && p.open()) ?? PAGES.find((p) => p.open()));

onMounted(() => {
  admin.applied = false;
  // Nothing to type in before the settings are read: they would replace it.
  admin.draft = admin.former = null;
  if (ofProject()) void loadSettings();
});
watch(() => store.projectId, () => ofProject() && void loadSettings());
watch(changes, (list) => list.length && (admin.applied = false));

function leave(): void {
  if (admin.busy) return;
  if (changes.value.length && !window.confirm(`Leave without applying ${count(changes.value.length, "change")}?`)) return;
  store.adminOpen = false;
  // The first role was given here: the project was not loaded.
  if (!store.boot) void boot();
}
</script>

<template>
  <div class="adminconsole flex h-full flex-col" @keydown.escape="leave">
    <header class="flex h-14 shrink-0 items-center gap-3 border-b border-line bg-surface px-4">
      <img src="../favicon.svg" alt="" width="28" height="28" />
      <strong class="truncate text-[15px]">Administration <span class="font-normal text-ink-soft">{{ page?.settings ? store.boot?.project.name : "" }}</span></strong>
      <button class="leaveadmin btn ml-auto" :disabled="admin.busy" @click="leave">Back to the documents</button>
    </header>
    <div class="flex min-h-0 flex-1 max-md:flex-col">
      <nav aria-label="Settings" class="flex shrink-0 flex-col gap-0.5 overflow-auto border-r border-line bg-surface p-2 text-sm md:w-[264px]">
        <input v-model="q" type="search" class="adminsearch field mb-2 shrink-0" aria-label="Find a setting" placeholder="Find a setting" />
        <button v-for="p in found" :key="p.id" class="adminpage h-10 shrink-0 rounded-md px-3 text-left hover:bg-accent-soft" :class="{ 'bg-accent-soft font-semibold text-accent': p.id === page?.id }" :aria-current="p.id === page?.id ? 'page' : undefined" @click="store.adminPage = p.id">{{ p.label }}</button>
        <p v-if="!found.length" class="px-3 py-2 text-ink-soft">No setting has this name.</p>
      </nav>
      <main class="min-w-0 flex-1 overflow-auto px-6 py-8 md:px-9">
        <div v-if="page" class="flex max-w-4xl flex-col gap-5">
          <div>
            <h1 class="text-2xl font-semibold">{{ page.label }}</h1>
            <p class="mt-1 text-ink-soft">{{ page.about }}</p>
          </div>
          <component :is="page.page" v-if="!page.settings || (admin.draft && admin.former)" />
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
    <p v-else-if="admin.error && admin.draft" class="readerror flex shrink-0 items-center gap-2 border-t border-line bg-surface px-5 py-3 text-sm text-warn" role="alert">{{ admin.error }} <button class="readagain btn ml-auto h-8" :disabled="admin.busy" @click="loadSettings">Read again</button></p>
    <p v-else-if="admin.applied" class="applied flex shrink-0 items-center gap-2 border-t border-line bg-surface px-5 py-3 text-sm" role="status">Applied, and written in the files of the project. Commit them with git to keep the history. <button class="btn ml-auto h-8 px-2" aria-label="Close this message" @click="admin.applied = false"><Icon name="close" :size="16" /></button></p>
  </div>
</template>
