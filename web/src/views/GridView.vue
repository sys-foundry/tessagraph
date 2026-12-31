<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { can, store, saveNow, pendingCount, loadAllBodies, staleBodies } from "../store";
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
 * composite UID from `/api/uidmap`, falling back to `id`.
 * v0.1.9 — logic extracted into the store (`gridRows`/`gridAfterEdit`)
 * so it can be unit-tested (Vitest). */
const source = computed<GridRow[]>(() => {
  void refusals.value;
  return gridRows(docId.value);
});
/** Counts the refused edits: the rows are drawn again without them. */
const refusals = ref(0);

// "All items" also shows documents that were never opened, or that changed since.
watch(
  [() => store.projectId, () => (store.gridScope === "all" && staleBodies() ? store.items : null)],
  ([, wanted], _former, onCleanup) => {
    if (!wanted) return;
    let current = true;
    onCleanup(() => (current = false));
    loadAllBodies().catch((err: unknown) => {
      if (current) store.status = `Statements not loaded: ${err instanceof Error ? err.message : String(err)}`;
    });
  },
  { immediate: true },
);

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
      <span class="ml-auto">{{ source.length }} item(s)</span>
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
