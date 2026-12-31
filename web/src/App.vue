<script setup lang="ts">
import { onMounted, onUnmounted, watchEffect } from "vue";
import { store, inDocument, pendingCount, saveNow, toggleSplit } from "./store";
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

function onKeydown(e: KeyboardEvent): void {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") {
    e.preventDefault();
    void saveNow();
  } else if (store.adminOpen) {
    return;
  } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
    e.preventDefault();
    store.searchOpen = true;
  } else if (e.altKey && e.key.toLowerCase() === "s" && inDocument.value) {
    e.preventDefault();
    toggleSplit();
  }
}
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
  <AdminConsole v-if="store.adminOpen" />
  <div v-else class="relative flex h-full flex-col">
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
