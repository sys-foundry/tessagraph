<script setup lang="ts">
import { onMounted, onUnmounted } from "vue";
import { store, saveNow, toggleSplit } from "./store";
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

function onKeydown(e: KeyboardEvent): void {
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
onMounted(() => window.addEventListener("keydown", onKeydown));
onUnmounted(() => window.removeEventListener("keydown", onKeydown));
</script>

<template>
  <div class="relative flex h-full flex-col">
    <Topbar />
    <div class="flex min-h-0 flex-1">
      <SidebarLeft v-if="store.leftOpen" />
      <main class="min-w-0 overflow-auto bg-canvas" :class="store.split.open ? 'w-1/2' : 'flex-1'">
        <DocumentView v-if="store.view === 'document'" />
        <GridView v-else-if="store.view === 'grid'" />
        <DiagramView v-else />
      </main>
      <!-- Split View : panneau secondaire 50/50, même store, même file PENDING. -->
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
    <!-- Statusbar : file PENDING, statut d'enregistrement, raccourcis. -->
    <footer class="statusbar flex h-8 shrink-0 items-center gap-3 border-t border-line bg-surface px-3 text-xs text-ink-soft">
      <span v-if="store.pending.length + store.pendingLinks.length + store.pendingAttrs.length > 0" class="font-medium text-accent">
        PENDING : {{ store.pending.length + store.pendingLinks.length + store.pendingAttrs.length }}
      </span>
      <span>{{ store.status }}</span>
      <span class="ml-auto">Ctrl+S enregistrer · Ctrl+K commandes · Alt+S split</span>
    </footer>
  </div>
</template>
