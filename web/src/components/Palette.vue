<script setup lang="ts">
import { ref, computed, watch, nextTick } from "vue";
import { store, saveNow, toggleSplit, refreshDoc } from "../store";
import { api, type SearchHit } from "../api";

/** Palette de commandes (Ctrl+K) : actions globales, documents,
 * résultats de recherche. Sobre — zéro dépendance externe. */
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
    { label: "◫  Basculer Split View", hint: "Alt+S", run: () => toggleSplit() },
    { label: "Enregistrer la file PENDING", hint: "Ctrl+S", run: () => void saveNow() },
  ];
  for (const d of store.boot?.docs ?? []) {
    out.push({
      label: `Ouvrir ${d.id} — ${d.title}`,
      run: () => {
        store.docId = d.id;
        store.selectedId = null;
        store.folio = 0;
        void refreshDoc();
      },
    });
  }
  return out;
});

const filtered = computed<Cmd[]>(() => {
  const needle = q.value.trim().toLowerCase();
  if (!needle) return cmds.value;
  return cmds.value.filter((c) => c.label.toLowerCase().includes(needle));
});

watch(
  () => store.searchOpen,
  async (open) => {
    if (!open) return;
    q.value = "";
    hits.value = [];
    await nextTick();
    input.value?.focus();
  },
);

async function onInput(): Promise<void> {
  const needle = q.value.trim();
  if (!needle) {
    hits.value = [];
    return;
  }
  hits.value = (await api.search(needle).catch(() => ({ rows: [] }))).rows;
}

function run(c: Cmd): void {
  close();
  c.run();
}

function openHit(h: SearchHit): void {
  close();
  store.selectedId = h.id;
  store.status = `Sélection : ${h.id}`;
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
        aria-label="Commande ou recherche"
        class="w-full bg-transparent px-4 py-3 text-sm outline-none"
        placeholder="Commande ou recherche…"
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
        <li v-if="filtered.length === 0 && hits.length === 0" class="px-4 py-2 text-xs text-ink-soft">Aucun résultat</li>
      </ul>
    </div>
  </div>
</template>
