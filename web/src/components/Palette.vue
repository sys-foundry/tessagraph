<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { administers, goToItem, openAdmin, openDoc, saveNow, store } from "../store";
import { api, type SearchHit } from "../api";
import { kindLabel } from "../labels";
import Icon from "./Icon.vue";

/** The one search (Ctrl+K): documents by title, then the items that hold the
 * words, then the places and actions. */
interface Entry {
  key: string;
  group: string;
  title: string;
  detail?: string;
  hit?: boolean;
  run: () => void;
}

const q = ref("");
const input = ref<HTMLInputElement | null>(null);
const list = ref<HTMLElement | null>(null);
const hits = ref<SearchHit[]>([]);
const at = ref(0);
/** The words that `hits` answers. */
const answered = ref("");

const has = (text: string): boolean => text.toLowerCase().includes(q.value.trim().toLowerCase());

const entries = computed<Entry[]>(() => {
  const docs = (store.boot?.docs ?? [])
    .filter((d) => has(`${d.id} ${d.title}`))
    .slice(0, q.value.trim() ? 5 : 50)
    .map((d) => ({
      key: `doc-${d.id}`,
      group: "Documents",
      title: d.title,
      detail: d.id,
      run: () => {
        store.gridScope = "doc";
        store.view = "document";
        void openDoc(d.id);
      },
    }));
  const kindOf = new Map(q.value.trim() ? store.items.map((i) => [i.id, i.kind]) : []);
  const items = hits.value.map((h) => ({
    key: `item-${h.id}`,
    group: "Items",
    title: h.title,
    detail: [h.id, kindOf.has(h.id) ? kindLabel(kindOf.get(h.id) ?? "") : "", h.snippet?.slice(0, 110)].filter(Boolean).join(" · "),
    hit: true,
    run: () => void goToItem(h.id),
  }));
  const actions: Entry[] = [
    { key: "home", group: "Go to", title: "Home", run: () => (store.view = "home") },
    { key: "trace", group: "Go to", title: "Traceability", run: () => (store.view = "trace") },
    ...(administers() ? [{ key: "admin", group: "Go to", title: "Administration", run: () => openAdmin() }] : []),
    { key: "save", group: "Go to", title: "Save the changes", detail: "Ctrl S", run: () => void saveNow() },
  ];
  return [...docs, ...items, ...actions.filter((a) => has(a.title))];
});

let timer: ReturnType<typeof setTimeout> | undefined;
// Only the answer to the last question is shown.
let searchRun = 0;

watch(
  () => store.searchOpen,
  async (open) => {
    searchRun++;
    clearTimeout(timer);
    if (!open) return;
    q.value = "";
    hits.value = [];
    answered.value = "";
    at.value = 0;
    await nextTick();
    input.value?.focus();
  },
);

/** Asks once the typing pauses, not at each letter. */
function onInput(): void {
  clearTimeout(timer);
  at.value = 0;
  const run = ++searchRun;
  const project = store.projectId;
  const needle = q.value.trim();
  if (!needle) {
    hits.value = [];
    answered.value = "";
    return;
  }
  timer = setTimeout(async () => {
    const rows = await api.search(needle).then((r) => r.rows ?? [], () => []);
    if (run !== searchRun || project !== store.projectId) return;
    hits.value = rows.slice(0, 50);
    answered.value = needle;
  }, 150);
}

function choose(e: Entry | undefined): void {
  if (!e) return;
  store.searchOpen = false;
  e.run();
}

function move(step: number): void {
  const n = entries.value.length;
  if (!n) return;
  at.value = (at.value + step + n) % n;
  void nextTick(() => list.value?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" }));
}
</script>

<template>
  <div v-if="store.searchOpen" class="fixed inset-0 z-40 bg-black/30 px-4" @click.self="store.searchOpen = false">
    <div class="palette mx-auto mt-16 max-w-2xl overflow-hidden rounded-lg border border-line bg-surface shadow-xl" role="dialog" aria-modal="true" aria-label="Search">
      <div class="flex items-center gap-3 border-b border-line px-4">
        <Icon name="search" />
        <input
          ref="input"
          v-model="q"
          role="combobox"
          aria-expanded="true"
          aria-controls="search-results"
          :aria-activedescendant="entries[at] ? 'found-' + at : undefined"
          aria-label="Search"
          class="h-13 flex-1 bg-transparent outline-none"
          placeholder="Search a requirement, a test, a document…"
          @input="onInput"
          @keydown.escape="store.searchOpen = false"
          @keydown.down.prevent="move(1)"
          @keydown.up.prevent="move(-1)"
          @keydown.enter="choose(entries[at])"
        />
      </div>
      <div id="search-results" ref="list" role="listbox" aria-label="Results" class="max-h-[60vh] overflow-auto py-2 text-sm">
        <template v-for="(e, i) in entries" :key="e.key">
          <p v-if="e.group !== entries[i - 1]?.group" class="px-4 pb-1 pt-2 text-xs font-semibold text-ink-soft">{{ e.group }}</p>
          <button :id="'found-' + i" role="option" tabindex="-1" :aria-selected="i === at" class="block w-full px-4 py-2 text-left" :class="[i === at ? 'bg-accent-soft' : '', e.hit ? 'searchhit' : '']" @mousemove="at = i" @click="choose(e)">
            {{ e.title }}<span v-if="e.detail" class="mt-0.5 block truncate text-xs text-ink-soft">{{ e.detail }}</span>
          </button>
        </template>
        <p v-if="q.trim() && answered === q.trim() && hits.length === 0" class="nohit px-4 py-3 text-ink-soft">No item holds “{{ q.trim() }}”.</p>
      </div>
    </div>
  </div>
</template>
