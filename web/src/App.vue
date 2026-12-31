<script setup lang="ts">
import { computed, onMounted, onUnmounted } from "vue";
import { boot, store, saveNow, toggleSplit } from "./store";
import Topbar from "./components/Topbar.vue";
import SidebarLeft from "./components/SidebarLeft.vue";
import PropertiesPanel from "./components/PropertiesPanel.vue";
import PanelHeader from "./components/PanelHeader.vue";
import Palette from "./components/Palette.vue";
import DataModals from "./components/DataModals.vue";
import ProjectPanels from "./components/ProjectPanels.vue";
import DocumentView from "./views/DocumentView.vue";
import GridView from "./views/GridView.vue";
import DiagramView from "./views/DiagramView.vue";
import SignIn from "./components/SignIn.vue";
import AccountMenu from "./components/AccountMenu.vue";
import { session, signInNeeded } from "./session";

/** Nothing is loaded before someone signs in; a page whose session ends stays
 * under the form, with its edits. */
const waiting = computed(() => session.accounts && (session.user === null || session.invitation !== ""));
const noProject = computed(() => session.accounts && store.projects.length === 0);

function onKeydown(e: KeyboardEvent): void {
  if (signInNeeded() || noProject.value) return;
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") {
    e.preventDefault();
    void saveNow();
  } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
    e.preventDefault();
    store.searchOpen = true;
  } else if (e.altKey && e.key.toLowerCase() === "s") {
    e.preventDefault();
    toggleSplit();
  }
}
const reload = (): void => location.reload();
onMounted(() => window.addEventListener("keydown", onKeydown));
onUnmounted(() => window.removeEventListener("keydown", onKeydown));
</script>

<template>
  <main v-if="session.unreachable" class="unreachable m-auto max-w-md p-6 text-center">
    <h1 class="text-lg font-semibold">The server does not answer</h1>
    <button type="button" class="mt-4 h-9 rounded border border-line bg-surface px-4 text-sm" @click="reload">Try again</button>
  </main>
  <SignIn v-if="signInNeeded()" @ready="boot()" />
  <div v-if="waiting || session.unreachable" />
  <div v-else-if="noProject" class="noproject flex h-full flex-col">
    <header class="flex h-11 items-center justify-between border-b border-line bg-surface px-3">
      <span class="text-sm font-semibold tracking-tight">Tessagraph</span><AccountMenu />
    </header>
    <main class="m-auto max-w-md p-6 text-center">
      <template v-if="store.status === 'No project'">
        <h1 class="text-lg font-semibold">No project is open to you yet</h1>
        <p class="mt-2 text-sm text-ink-soft">
          Ask an administrator for a role in a project, and give them your login: <strong>{{ session.user?.login }}</strong>.
        </p>
        <p v-if="session.user?.server_admin" class="mt-2 text-sm text-ink-soft">
          You administer this server. That gives no access to the projects: give yourself a role in one first.
        </p>
      </template>
      <p v-else class="text-sm text-ink-soft">{{ store.status || "Loading…" }}</p>
      <button v-if="store.status" type="button" class="mt-4 h-9 rounded border border-line bg-surface px-4 text-sm" @click="boot()">Check again</button>
    </main>
  </div>
  <!-- Under the sign-in form, the keyboard must not reach the document. -->
  <div v-else class="workspace relative flex h-full flex-col" :inert="signInNeeded()">
    <Topbar />
    <div class="flex min-h-0 flex-1">
      <SidebarLeft v-if="store.leftOpen" />
      <main class="min-w-0 overflow-auto bg-canvas" :class="store.split.open ? 'w-1/2' : 'flex-1'">
        <DocumentView v-if="store.view === 'document'" />
        <GridView v-else-if="store.view === 'grid'" />
        <DiagramView v-else />
      </main>
      <!-- Split View: secondary panel 50/50, same store, same PENDING queue. -->
      <section v-if="store.split.open" class="flex min-w-0 w-1/2 flex-col border-l border-line">
        <PanelHeader side="second" @close="toggleSplit()" />
        <div class="min-h-0 flex-1 overflow-auto bg-canvas">
          <DocumentView v-if="store.split.view === 'document'" side="second" />
          <GridView v-else-if="store.split.view === 'grid'" side="second" />
          <DiagramView v-else side="second" />
        </div>
      </section>
      <PropertiesPanel v-if="store.rightOpen && !store.split.open" />
    </div>
    <Palette />
    <DataModals />
    <ProjectPanels />
    <!-- Status bar: PENDING queue, save status, shortcuts. -->
    <footer class="statusbar flex h-8 shrink-0 items-center gap-3 border-t border-line bg-surface px-3 text-xs text-ink-soft">
      <span v-if="store.pending.length + store.pendingLinks.length + store.pendingAttrs.length > 0" class="font-medium text-accent">
        PENDING: {{ store.pending.length + store.pendingLinks.length + store.pendingAttrs.length }}
      </span>
      <span>{{ store.status }}</span>
      <span class="ml-auto">Ctrl+S save · Ctrl+K commands · Alt+S split</span>
    </footer>
  </div>
</template>
