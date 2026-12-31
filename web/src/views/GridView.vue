<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { store, loadAllBodies, staleBodies } from "../store";
import { count, humanise } from "../labels";
import { gridRows, gridAfterEdit, type GridEdit, type GridRow } from "../grid";

const props = defineProps<{ side?: "main" | "second" | undefined }>();

const docId = computed(() => (props.side === "second" ? store.split.docId : store.docId));

/** The rows of a table are read-only: the file is their source. */
const readonly = (cell: { model?: { readonly?: boolean } }): boolean => cell.model?.readonly ?? false;

const columns = [
  { name: "Number", prop: "uid", size: 150, readonly: true },
  { name: "Type", prop: "kind", size: 105, readonly: true },
  { name: "Title", prop: "title", size: 240, readonly },
  { name: "Status", prop: "status", size: 90, readonly },
  { name: "Text", prop: "statement", size: 200, readonly },
  { name: "Rationale", prop: "rationale", size: 120, readonly },
  { name: "Section", prop: "section", size: 90, readonly },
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
    <div class="mb-2 flex shrink-0 flex-wrap items-center gap-4 px-2 text-sm text-ink-soft">
      <label class="flex items-center gap-2">Status
        <select v-model="store.statusFilter" class="gridfilter field h-8 w-auto">
          <option value="">All</option>
          <option v-for="st in store.boot?.statuses ?? []" :key="st" :value="st">{{ humanise(st) }}</option>
        </select>
      </label>
      <label class="flex items-center gap-2">Type
        <select v-model="store.kindFilter" class="gridkind field h-8 w-auto">
          <option value="">All</option>
          <option v-for="k in store.boot?.kinds ?? []" :key="k.kind" :value="k.kind">{{ k.label }}</option>
        </select>
      </label>
      <span class="ml-auto">{{ count(source.length, "item") }}</span>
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
