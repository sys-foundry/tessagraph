<script setup lang="ts">
import Icon from "./Icon.vue";
import { ref, watch } from "vue";
import { store, refreshAll } from "../store";
import { api, type BaselineRowDto } from "../api";

/** Light modals of the Data ▾ menu: PDF Redline (from/to = baselines +
 * worktree) and Excel Import (.xlsx) — import WITHOUT a page reload
 * (`refreshAll` reloads the reactive store, not `window.location`).
 * v0.1.6 — redline via `fetch`: the server's JSON error message
 * shows in the modal (no more silent failure of `<a download>`),
 * `from === to` blocked, two distinct references pre-selected. */

const baselines = ref<BaselineRowDto[]>([]);
const from = ref("worktree");
const to = ref("worktree");
const err = ref("");
const busy = ref(false);

watch(
  () => store.redlineOpen,
  async (open) => {
    if (!open) return;
    err.value = "";
    baselines.value = (await api.baselines().catch(() => null))?.rows ?? [];
    // Pre-select two valid DISTINCT references when available
    // (the oldest baseline -> the current state).
    from.value = baselines.value[baselines.value.length - 1]?.name ?? "worktree";
    to.value = baselines.value.length > 1 ? (baselines.value[0]!.name as string) : "worktree";
    if (from.value === to.value) to.value = "worktree";
  },
);

async function download(): Promise<void> {
  if (busy.value) return;
  if (from.value === to.value) {
    err.value = "Pick two distinct references (from ≠ to).";
    return;
  }
  busy.value = true;
  err.value = "";
  // Another document may be opened while the PDF is made.
  const docId = store.docId;
  try {
    const res = await fetch(api.redlineUrl(docId, from.value, to.value));
    if (!res.ok) {
      const j = (await res.json().catch(() => null)) as { error?: string } | null;
      throw new Error(j?.error ?? `HTTP ${res.status}`);
    }
    const blob = await res.blob();
    if ((await blob.slice(0, 5).text()) !== "%PDF-") throw new Error("response is not a PDF");
    const a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = `${docId}-redline.pdf`;
    a.click();
    URL.revokeObjectURL(a.href);
    store.status = "Redline PDF downloaded";
    store.redlineOpen = false;
  } catch (e) {
    err.value = e instanceof Error ? e.message : String(e);
  } finally {
    busy.value = false;
  }
}

const importName = ref("");
const importFile = ref<File | null>(null);

function onFile(e: Event): void {
  const f = (e.target as HTMLInputElement).files?.[0] ?? null;
  importFile.value = f;
  if (f && !importName.value) {
    importName.value = f.name.replace(/\.xlsx$/i, "").replace(/[^A-Za-z0-9_-]/g, "_") || "import";
  }
}

async function doImport(): Promise<void> {
  if (!importFile.value) {
    store.status = "Import: pick a .xlsx file";
    return;
  }
  try {
    const res = await api.importXlsx(importName.value || "import", await importFile.value.arrayBuffer());
    store.status = `Import: ${res.imported} item(s) -> tables/${res.table}`;
    await refreshAll();
    store.importOpen = false;
    importFile.value = null;
    importName.value = "";
  } catch (err) {
    store.status = `Import failed: ${err instanceof Error ? err.message : String(err)}`;
  }
}
</script>

<template>
  <!-- PDF Redline -->
  <div v-if="store.redlineOpen" class="absolute inset-0 z-40 bg-black/30" @click.self="store.redlineOpen = false">
    <div class="mx-auto mt-24 w-[440px] rounded border border-line bg-surface p-4 shadow-xl">
      <div class="flex items-center justify-between">
        <h2 class="text-sm font-semibold">PDF Redline — {{ store.docId }}</h2>
        <button aria-label="Close" class="redline-close flex h-6 w-6 items-center justify-center rounded text-ink-soft hover:bg-accent-soft" @click="store.redlineOpen = false"><Icon name="close" :size="15" /></button>
      </div>
      <label for="redline-from" class="mt-3 block text-xs text-ink-soft">From (baseline)</label>
      <select id="redline-from" v-model="from" class="redline-from mt-1 h-8 w-full rounded border border-line bg-surface px-2 text-sm">
        <option v-for="b in baselines" :key="b.name" :value="b.name">{{ b.name }}</option>
        <option value="worktree">worktree (current state)</option>
      </select>
      <label for="redline-to" class="mt-2 block text-xs text-ink-soft">To</label>
      <select id="redline-to" v-model="to" class="redline-to mt-1 h-8 w-full rounded border border-line bg-surface px-2 text-sm">
        <option v-for="b in baselines" :key="b.name" :value="b.name">{{ b.name }}</option>
        <option value="worktree">worktree (current state)</option>
      </select>
      <p v-if="from === to" class="mt-2 text-xs text-warn">"From" and "To" are identical — pick two distinct references.</p>
      <p v-if="err" class="redline-error mt-2 rounded border border-warn/40 bg-warn/10 px-2 py-1 text-xs text-warn">{{ err }}</p>
      <button
        class="redline-go mt-4 block w-full rounded px-3 py-2 text-center text-sm text-white"
        :class="from === to ? 'cursor-not-allowed bg-line text-ink-soft' : 'bg-accent'"
        :disabled="from === to || busy"
        @click="download"
      >{{ busy ? "Generating…" : "Download redline" }}</button>
    </div>
  </div>

  <!-- Import Excel -->
  <div v-if="store.importOpen" class="absolute inset-0 z-40 bg-black/30" @click.self="store.importOpen = false">
    <div class="mx-auto mt-24 w-[440px] rounded border border-line bg-surface p-4 shadow-xl">
      <div class="flex items-center justify-between">
        <h2 class="text-sm font-semibold">Import Excel (.xlsx)</h2>
        <button aria-label="Close" class="flex h-6 w-6 items-center justify-center rounded text-ink-soft hover:bg-accent-soft" @click="store.importOpen = false"><Icon name="close" :size="15" /></button>
      </div>
      <input
        type="file"
        accept=".xlsx"
        id="import-file"
        aria-label="Excel file to import"
        class="import-file mt-3 block w-full rounded border border-line bg-canvas px-2 py-2 text-sm"
        @change="onFile"
      />
      <label for="import-name" class="mt-2 block text-xs text-ink-soft">Table name</label>
      <input
        id="import-name"
        v-model="importName"
        class="import-name mt-1 h-8 w-full rounded border border-line bg-surface px-2 text-sm outline-none focus:border-accent"
        placeholder="e.g. supplier_risks"
      />
      <button class="import-submit mt-4 w-full rounded bg-accent px-3 py-2 text-sm text-white" @click="doImport">Import</button>
      <p class="mt-2 text-xs text-ink-soft">Imported items appear immediately, without a page reload.</p>
    </div>
  </div>
</template>
