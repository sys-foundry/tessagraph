<script setup lang="ts">
import { ref, computed, watch, nextTick } from "vue";
import { store, saveNow, toggleSplit, openDoc, openItem } from "../store";
import { api, type SearchHit } from "../api";

/** Command palette (Ctrl+K): global actions, documents,
 * search results. Minimal — zero external dependencies. */
const q = ref("");
const input = ref<HTMLInputElement | null>(null);
const hits = ref<SearchHit[]>([]);

interface Cmd {
  label: string;
  hint?: string;
  run: () => void;
}

const cmds = computed<Cmd[]>(() => {
  const out: Cmd[] = [
    { label: "◫  Toggle Split View", hint: "Alt+S", run: () => toggleSplit() },
    { label: "Save the PENDING queue", hint: "Ctrl+S", run: () => void saveNow() },
  ];
  for (const d of store.boot?.docs ?? []) {
    out.push({
      label: `Open ${d.id} — ${d.title}`,
      run: () => void openDoc(d.id),
    });
  }
  return out;
});

/** Commands shown at once: a large project has thousands of documents. */
const SHOWN = 50;

const filtered = computed<Cmd[]>(() => {
  const needle = q.value.trim().toLowerCase();
  return cmds.value.filter((c) => c.label.toLowerCase().includes(needle)).slice(0, SHOWN);
});

// Only the answer to the last question is shown.
let searchRun = 0;

watch(
  () => store.searchOpen,
  async (open) => {
    searchRun++;
    if (!open) return;
    q.value = "";
    hits.value = [];
    await nextTick();
    input.value?.focus();
  },
);

async function onInput(): Promise<void> {
  const run = ++searchRun;
  const project = store.projectId;
  const needle = q.value.trim();
  if (!needle) {
    hits.value = [];
    return;
  }
  const rows = (await api.search(needle).catch(() => ({ rows: [] }))).rows;
  if (run === searchRun && project === store.projectId) hits.value = rows;
}

function run(c: Cmd): void {
  close();
  c.run();
}

function openHit(h: SearchHit): void {
  close();
  void openItem(h.id);
}

function runFirst(): void {
  const c = filtered.value[0];
  if (c) {
    run(c);
    return;
  }
  const h = hits.value[0];
  if (h) openHit(h);
}

function close(): void {
  store.searchOpen = false;
}
</script>

<template>
  <div v-if="store.searchOpen" class="absolute inset-0 z-40 bg-black/30" @click.self="close">
    <div class="palette mx-auto mt-16 w-[560px] overflow-hidden rounded border border-line bg-surface shadow-xl">
      <input
        ref="input"
        v-model="q"
        aria-label="Command or search"
        class="w-full bg-transparent px-4 py-3 text-sm outline-none"
        placeholder="Command or search…"
        @input="onInput"
        @keydown.escape="close"
        @keydown.enter="runFirst"
      />
      <ul class="max-h-80 overflow-auto border-t border-line py-1 text-sm">
        <li v-for="c in filtered" :key="c.label">
          <button class="block w-full px-4 py-2 text-left hover:bg-accent-soft" @click="run(c)">
            {{ c.label }}
            <span v-if="c.hint" class="float-right text-xs text-ink-soft">{{ c.hint }}</span>
          </button>
        </li>
        <li v-for="h in hits" :key="h.id">
          <button class="block w-full px-4 py-2 text-left hover:bg-accent-soft" @click="openHit(h)">
            {{ h.id }} — {{ h.title }}
          </button>
        </li>
        <li v-if="filtered.length === 0 && hits.length === 0" class="px-4 py-2 text-xs text-ink-soft">No results</li>
      </ul>
    </div>
  </div>
</template>
