<script setup lang="ts">
import { computed, onMounted, onUnmounted, watchEffect } from "vue";
import { boot, store, inDocument, openAdmin, pendingCount, saveNow, toggleSplit } from "./store";
import Topbar from "./components/Topbar.vue";
import DocBar from "./components/DocBar.vue";
import HelpPanel from "./components/HelpPanel.vue";
import SidebarLeft from "./components/SidebarLeft.vue";
import PropertiesPanel from "./components/PropertiesPanel.vue";
import PanelHeader from "./components/PanelHeader.vue";
import Palette from "./components/Palette.vue";
import DataModals from "./components/DataModals.vue";
import ProjectPanels from "./components/ProjectPanels.vue";
import DocumentView from "./views/DocumentView.vue";
import GridView from "./views/GridView.vue";
import DiagramView from "./views/DiagramView.vue";
import HomeView from "./views/HomeView.vue";
import TraceView from "./views/TraceView.vue";
import AdminConsole from "./admin/AdminConsole.vue";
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
  } else if (store.adminOpen) {
    return;
  } else if (e.key === "Escape") {
    store.redlineOpen = store.importOpen = false;
  } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
    e.preventDefault();
    store.searchOpen = true;
  } else if (e.altKey && e.key.toLowerCase() === "s" && inDocument.value) {
    e.preventDefault();
    toggleSplit();
  }
}
const reload = (): void => location.reload();
/** The browser asks before it closes a page with changes to save. */
function onLeave(e: BeforeUnloadEvent): void {
  if (pendingCount.value > 0) e.preventDefault();
}
onMounted(() => {
  window.addEventListener("keydown", onKeydown);
  window.addEventListener("beforeunload", onLeave);
});
onUnmounted(() => {
  window.removeEventListener("keydown", onKeydown);
  window.removeEventListener("beforeunload", onLeave);
});

watchEffect(() => {
  document.documentElement.dataset.accent = store.boot?.project.accent ?? "blue";
});
</script>

<template>
  <main v-if="session.unreachable" class="unreachable m-auto max-w-md p-6 text-center">
    <h1 class="text-lg font-semibold">The server does not answer</h1>
    <button type="button" class="mt-4 h-9 rounded border border-line bg-surface px-4 text-sm" @click="reload">Try again</button>
  </main>
  <SignIn v-if="signInNeeded()" @ready="boot()" />
  <div v-if="waiting || session.unreachable" />
  <AdminConsole v-else-if="store.adminOpen" :inert="signInNeeded()" />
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
      <button type="button" v-if="store.status === 'No project' && session.user?.server_admin" class="openadmin ml-2 mt-4 h-9 rounded bg-accent px-4 text-sm text-white" @click="openAdmin('roles')">Give a role</button>
    </main>
    <ProjectPanels />
  </div>
  <!-- Under the sign-in form, the keyboard must not reach the document. -->
  <div v-else class="workspace relative flex h-full flex-col" :inert="signInNeeded()">
    <Topbar />
    <div class="flex min-h-0 flex-1">
      <SidebarLeft v-if="store.leftOpen" />
      <div class="flex min-w-0 flex-1 flex-col">
        <DocBar v-if="inDocument" />
        <div class="flex min-h-0 flex-1">
          <main class="min-w-0 overflow-auto bg-canvas" :class="inDocument && store.split.open ? 'w-1/2' : 'flex-1'">
            <HomeView v-if="store.view === 'home'" />
            <TraceView v-else-if="store.view === 'trace'" />
            <DocumentView v-else-if="store.view === 'document'" />
            <GridView v-else-if="store.view === 'grid'" />
            <DiagramView v-else />
          </main>
          <!-- Split View: secondary panel 50/50, same store, same PENDING queue. -->
          <section v-if="inDocument && store.split.open" class="flex min-w-0 w-1/2 flex-col border-l border-line">
            <PanelHeader side="second" @close="toggleSplit()" />
            <div class="min-h-0 flex-1 overflow-auto bg-canvas">
              <DocumentView v-if="store.split.view === 'document'" side="second" />
              <GridView v-else-if="store.split.view === 'grid'" side="second" />
              <DiagramView v-else side="second" />
            </div>
          </section>
          <PropertiesPanel v-if="inDocument && store.rightOpen && !store.split.open" />
        </div>
      </div>
    </div>
    <Palette />
    <DataModals />
    <ProjectPanels />
    <HelpPanel />
    <footer class="statusbar flex h-7 shrink-0 items-center border-t border-line bg-surface px-4 text-xs text-ink-soft" role="status">{{ store.status }}</footer>
  </div>
</template>
