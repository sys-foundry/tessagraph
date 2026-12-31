<script setup lang="ts">
import { cancelPending, pendingCount, saveNow, store, switchProject } from "../store";
import { count } from "../labels";
import Icon from "./Icon.vue";
import AccountMenu from "./AccountMenu.vue";

/** The bar that never changes: where I am, search, and whether my work is
 * saved. What acts on a document is in DocBar. */
function discardAll(): void {
  if (window.confirm(`Discard ${count(pendingCount.value, "unsaved change")}?`)) cancelPending();
}
</script>

<template>
  <header class="relative z-20 flex h-14 shrink-0 items-center gap-3 border-b border-line bg-surface px-4">
    <button class="btn border-transparent px-2" :aria-label="store.leftOpen ? 'Hide the menu' : 'Show the menu'" :aria-expanded="store.leftOpen" title="Menu" @click="store.leftOpen = !store.leftOpen"><Icon name="menu" /></button>
    <img src="../favicon.svg" alt="" width="28" height="28" />
    <select
      v-if="store.projects.length > 1"
      aria-label="Active project"
      class="projectselect h-9 min-w-0 max-w-64 truncate rounded-md border border-transparent bg-surface pr-2 text-[15px] font-semibold hover:border-line"
      :value="(store.projectGuard, store.projectId)"
      @change="switchProject(($event.target as HTMLSelectElement).value)"
    >
      <option v-for="p in store.projects" :key="p.id" :value="p.id">{{ p.name }}</option>
    </select>
    <strong v-else class="projectname min-w-24 max-w-64 truncate text-[15px]">{{ store.boot?.project.name ?? "Tessagraph" }}</strong>

    <button class="searchopen mx-auto flex h-10 w-full min-w-10 max-w-xl items-center gap-2 overflow-hidden rounded-md border border-line px-3 text-left text-sm text-ink-soft hover:border-accent" @click="store.searchOpen = true">
      <Icon name="search" />
      <span class="flex-1 truncate">Search a requirement, a test, a document…</span>
      <kbd class="hidden text-xs lg:inline">Ctrl K</kbd>
    </button>

    <span class="savestate hidden whitespace-nowrap text-sm lg:inline" :class="pendingCount ? 'font-medium text-ink' : 'text-ink-soft'" aria-live="polite">{{ store.saving ? "Saving…" : pendingCount ? count(pendingCount, "unsaved change") : "All changes saved" }}</span>
    <button v-if="pendingCount" class="discard btn" @click="discardAll">Discard</button>
    <button class="save btn btn-main" title="Save (Ctrl+S)" :disabled="pendingCount === 0 || store.saving" @click="saveNow()">Save</button>
    <button class="btn px-3" aria-label="Help" title="Help" @click="store.helpOpen = true">?</button>
    <AccountMenu />
  </header>
</template>
