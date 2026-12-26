<script setup lang="ts">
import { computed } from "vue";
import { store, saveNow, pendingCount } from "../store";
import { gridRows, gridAfterEdit, type GridRow } from "../grid";

const props = defineProps<{ side?: "main" | "second" | undefined }>();

const columns = [
  { name: "uid", prop: "uid", size: 150, readonly: true },
  { name: "kind", prop: "kind", size: 105, readonly: true },
  { name: "title", prop: "title", size: 240, readonly: false },
  { name: "status", prop: "status", size: 90, readonly: false },
  { name: "statement", prop: "statement", size: 200, readonly: false },
  { name: "rationale", prop: "rationale", size: 120, readonly: false },
  { name: "section", prop: "section", size: 90, readonly: false },
];

/** v0.1.7 — périmètre : par défaut la grille ne montre que le document
 * courant (`store.docId`), bascule « Tous les objets » possible ; un clic
 * sur un type d'Artefacts passe automatiquement en « Tous les objets ».
 * Statement = le corps réel `body_md` (cache partagé du store) ; UID =
 * UID composé de `/api/uidmap`, repli sur `id`.
 * v0.1.9 — logique extraite dans le store (`gridRows`/`gridAfterEdit`)
 * pour être testée unitairement (Vitest). */
const source = computed<GridRow[]>(() => gridRows());

/** afteredit : détail { val, prop, rowIndex } — miroir local + PENDING
 * (lignes CSV `readonly` verrouillées ; statement → body_md, rationale →
 * attrs, les autres champs scalaires → pending). Chaque édition alimente
 * le compteur `Enregistrer (N)` (Topbar + bandeau en tête de grille). */
function onAfterEdit(e: Event): void {
  const detail = (e as CustomEvent).detail as
    | { val: string; prop?: string; rowIndex?: number }
    | undefined;
  if (!detail) return;
  gridAfterEdit(detail);
}

function onSelection(e: Event): void {
  const detail = (e as CustomEvent<{ rows?: Record<number, boolean> }>).detail;
  const first = detail?.rows ? Number(Object.keys(detail.rows)[0]) : Number.NaN;
  if (!Number.isNaN(first)) {
    const item = source.value[first];
    if (!item) return;
    if (props.side === "second") store.split.selectedId = item.id;
    else store.selectedId = item.id;
  }
}
</script>

<template>
  <!-- Fix 0.1.5 : revo-grid (Stencil) n'a AUCUNE dimension intrinsèque
       (rendu 0×0 en display:inline) — hauteur pleine explicite. -->
  <div class="flex h-full min-h-0 flex-col bg-surface p-2">
    <div class="mb-1 flex shrink-0 items-center gap-2 text-xs text-ink-soft">
      <span>Statut :</span>
      <input
        aria-label="Filtrer par statut"
        class="gridfilter h-6 w-32 rounded border border-line bg-canvas px-2 outline-none focus:border-accent"
        placeholder="filtre…"
        :value="store.statusFilter"
        @input="store.statusFilter = ($event.target as HTMLInputElement).value"
      />
      <button v-if="store.kindFilter" class="subbtn text-accent" @click="store.kindFilter = ''">type : {{ store.kindFilter }} ×</button>
      <span class="ml-auto">{{ source.length }} objet(s)</span>
      <!-- v0.1.7 : enregistrement visible en tête de grille dès PENDING > 0. -->
      <button v-if="pendingCount > 0" class="gridsave shrink-0 rounded bg-accent px-2 py-0.5 text-[11px] text-white" @click="saveNow()">Enregistrer ({{ pendingCount }}) · Ctrl+S</button>
    </div>
    <!-- v0.1.7 : périmètre Document courant / Tous les objets. -->
    <div class="mb-1 flex shrink-0 items-center gap-2 text-[11px]">
      <span class="text-ink-soft">Périmètre :</span>
      <div class="scopeswitch flex items-center overflow-hidden rounded border border-line">
        <button
          class="scope-doc px-2 py-0.5"
          :class="store.gridScope === 'doc' ? 'bg-accent text-white' : 'text-ink-soft hover:bg-accent-soft'"
          @click="store.gridScope = 'doc'"
        >Document courant</button>
        <button
          class="scope-all px-2 py-0.5"
          :class="store.gridScope === 'all' ? 'bg-accent text-white' : 'text-ink-soft hover:bg-accent-soft'"
          @click="store.gridScope = 'all'"
        >Tous les objets</button>
      </div>
      <span class="text-ink-soft">{{ store.docId }}</span>
    </div>
    <div class="gridhost min-h-0 flex-1">
      <revo-grid
        class="grid-el"
        :source="source"
        :columns="columns"
        :readonly="false"
        :resize="true"
        :sortable="true"
        @afteredit="onAfterEdit"
        @selectionChanged="onSelection"
      />
    </div>
  </div>
</template>

<style scoped>
.gridhost {
  height: 100%;
  min-height: 0;
}
.grid-el {
  display: block;
  width: 100%;
  height: 100%;
}
</style>
