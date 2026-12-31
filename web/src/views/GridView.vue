<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { can, store, saveNow, pendingCount, loadRows } from "../store";
import { gridRows, gridAfterEdit, type GridEdit, type GridRow } from "../grid";

const props = defineProps<{ side?: "main" | "second" | undefined }>();

const docId = computed(() => (props.side === "second" ? store.split.docId : store.docId));

/** The rows of a table are read-only: the file is their source. */
const readonly = (cell: { model?: { readonly?: boolean } }): boolean => (cell.model?.readonly ?? false) || !can("author");

const columns = [
  { name: "uid", prop: "uid", size: 150, readonly: true },
  { name: "kind", prop: "kind", size: 105, readonly: true },
  { name: "title", prop: "title", size: 240, readonly },
  { name: "status", prop: "status", size: 90, readonly },
  { name: "statement", prop: "statement", size: 200, readonly },
  { name: "rationale", prop: "rationale", size: 120, readonly },
  { name: "section", prop: "section", size: 90, readonly },
];

/** v0.1.7 — scope: by default the grid shows only the current document
 * (`store.docId`), switchable to "All items"; clicking an Artefacts kind
 * automatically switches to "All items".
 * Statement = the real `body_md` body (store shared cache); UID =
 * composite UID, falling back to `id`.
 * v0.1.9 — logic extracted into the store (`gridRows`/`gridAfterEdit`)
 * so it can be unit-tested (Vitest). */
const source = computed<GridRow[]>(() => {
  void refusals.value;
  return gridRows(docId.value);
});
/** Counts the refused edits: the rows are drawn again without them. */
const refusals = ref(0);

const all = computed(() => store.gridScope === "all");

// "All items" reads its rows from the server, which filters them.
watch(
  () => [store.projectId, store.gridScope, store.kindFilter, store.statusFilter],
  (_now, _former, onCleanup) => {
    if (!all.value) return;
    let current = true;
    onCleanup(() => (current = false));
    loadRows().catch((err: unknown) => {
      if (current) notLoaded(err);
    });
  },
  { immediate: true },
);

/** Rows that match and that are not loaded: the grid says so. */
const more = computed(() => all.value && store.listed.loaded < store.listed.total);
const reading = ref(false);
async function readMore(): Promise<void> {
  if (reading.value) return;
  reading.value = true;
  await loadRows(true).catch(notLoaded);
  reading.value = false;
}
function notLoaded(err: unknown): void {
  store.status = `Rows not loaded: ${err instanceof Error ? err.message : String(err)}`;
}

/** afteredit: detail { val, prop, rowIndex } — local mirror + PENDING
 * (CSV `readonly` rows locked; statement -> body_md, rationale ->
 * attrs, other scalar fields -> pending). Each edit feeds the
 * `Save (N)` counter (Topbar + grid head banner). */
function onAfterEdit(e: Event): void {
  const detail = (e as CustomEvent<GridEdit | undefined>).detail;
  if (detail && !gridAfterEdit(detail, docId.value)) refusals.value++;
}

/** The row whose cell takes the focus is the selected item. */
function onFocus(e: Event): void {
  const id = (e as CustomEvent<{ model?: { id?: string } } | undefined>).detail?.model?.id;
  if (!id) return;
  if (props.side === "second") store.split.selectedId = id;
  else store.selectedId = id;
}
</script>

<template>
  <!-- Fix 0.1.5: revo-grid (Stencil) has NO intrinsic dimension
       (0×0 rendering in display:inline) — explicit full height. -->
  <div class="flex h-full min-h-0 flex-col bg-surface p-2">
    <div class="mb-1 flex shrink-0 items-center gap-2 text-xs text-ink-soft">
      <span>Status:</span>
      <input
        aria-label="Filter by status"
        class="gridfilter h-6 w-32 rounded border border-line bg-canvas px-2 outline-none focus:border-accent"
        placeholder="filter…"
        :value="store.statusFilter"
        @input="store.statusFilter = ($event.target as HTMLInputElement).value"
      />
      <button v-if="store.kindFilter" class="subbtn text-accent" @click="store.kindFilter = ''">type: {{ store.kindFilter }} ×</button>
      <span class="gridcount ml-auto" :title="more ? 'Sorting a column sorts the rows that are loaded' : ''">{{ more ? `${source.length} of ${store.listed.total}` : source.length }} item(s)</span>
      <button v-if="more" class="gridmore subbtn shrink-0 text-accent" :disabled="reading" @click="readMore">Load more</button>
      <!-- v0.1.7: saving visible at the top of the grid as soon as PENDING > 0. -->
      <button v-if="pendingCount > 0" class="gridsave shrink-0 rounded bg-accent px-2 py-0.5 text-[11px] text-white" @click="saveNow()">Save ({{ pendingCount }}) · Ctrl+S</button>
    </div>
    <!-- v0.1.7: scope Current document / All items. -->
    <div class="mb-1 flex shrink-0 items-center gap-2 text-[11px]">
      <span class="text-ink-soft">Scope:</span>
      <div class="scopeswitch flex items-center overflow-hidden rounded border border-line">
        <button
          class="scope-doc px-2 py-0.5"
          :class="store.gridScope === 'doc' ? 'bg-accent text-white' : 'text-ink-soft hover:bg-accent-soft'"
          @click="store.gridScope = 'doc'"
        >Current document</button>
        <button
          class="scope-all px-2 py-0.5"
          :class="store.gridScope === 'all' ? 'bg-accent text-white' : 'text-ink-soft hover:bg-accent-soft'"
          @click="store.gridScope = 'all'"
        >All items</button>
      </div>
      <span class="text-ink-soft">{{ docId }}</span>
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
        @afterfocus="onFocus"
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
