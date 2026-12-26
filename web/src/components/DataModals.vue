<script setup lang="ts">
import { ref, watch } from "vue";
import { store, refreshAll } from "../store";
import { api, type BaselineRowDto } from "../api";

/** Modales légères du menu Données ▾ : PDF Redline (from/to = baselines +
 * worktree) et Import Excel (.xlsx) — import SANS rechargement de page
 * (`refreshAll` recharge le store réactif, pas `window.location`).
 * v0.1.6 — redline via `fetch` : le message d'erreur JSON du serveur
 * s'affiche dans la modale (plus d'échec silencieux du `<a download>`),
 * `from === to` bloqué, deux références distinctes pré-sélectionnées. */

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
    // Pré-sélection de deux références DISTINCTES valides quand disponibles
    // (la plus ancienne baseline → l'état courant).
    from.value = baselines.value[baselines.value.length - 1]?.name ?? "worktree";
    to.value = baselines.value.length > 1 ? (baselines.value[0]!.name as string) : "worktree";
    if (from.value === to.value) to.value = "worktree";
  },
);

async function download(): Promise<void> {
  if (busy.value) return;
  if (from.value === to.value) {
    err.value = "Choisissez deux références distinctes (depuis ≠ vers).";
    return;
  }
  busy.value = true;
  err.value = "";
  try {
    const res = await fetch(api.redlineUrl(store.docId, from.value, to.value));
    if (!res.ok) {
      const j = (await res.json().catch(() => null)) as { error?: string } | null;
      throw new Error(j?.error ?? `HTTP ${res.status}`);
    }
    const blob = await res.blob();
    if ((await blob.slice(0, 5).text()) !== "%PDF-") throw new Error("la réponse n'est pas un PDF");
    const a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = `${store.docId}-redline.pdf`;
    a.click();
    URL.revokeObjectURL(a.href);
    store.status = "Redline PDF téléchargé";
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
    store.status = "Importer : choisir un fichier .xlsx";
    return;
  }
  try {
    const res = await api.importXlsx(importName.value || "import", await importFile.value.arrayBuffer());
    store.status = `Import : ${res.imported} objet(s) → tables/${res.table}`;
    await refreshAll();
    store.importOpen = false;
    importFile.value = null;
    importName.value = "";
  } catch (err) {
    store.status = `Import impossible : ${err instanceof Error ? err.message : String(err)}`;
  }
}
</script>

<template>
  <!-- PDF Redline -->
  <div v-if="store.redlineOpen" class="absolute inset-0 z-40 bg-black/30" @click.self="store.redlineOpen = false">
    <div class="mx-auto mt-24 w-[440px] rounded border border-line bg-surface p-4 shadow-xl">
      <div class="flex items-center justify-between">
        <h2 class="text-sm font-semibold">PDF Redline — {{ store.docId }}</h2>
        <button class="redline-close h-6 w-6 rounded text-ink-soft hover:bg-accent-soft" @click="store.redlineOpen = false">×</button>
      </div>
      <label for="redline-from" class="mt-3 block text-xs text-ink-soft">Depuis (baseline)</label>
      <select id="redline-from" v-model="from" class="redline-from mt-1 h-8 w-full rounded border border-line bg-surface px-2 text-sm">
        <option v-for="b in baselines" :key="b.name" :value="b.name">{{ b.name }}</option>
        <option value="worktree">worktree (état courant)</option>
      </select>
      <label for="redline-to" class="mt-2 block text-xs text-ink-soft">Vers</label>
      <select id="redline-to" v-model="to" class="redline-to mt-1 h-8 w-full rounded border border-line bg-surface px-2 text-sm">
        <option v-for="b in baselines" :key="b.name" :value="b.name">{{ b.name }}</option>
        <option value="worktree">worktree (état courant)</option>
      </select>
      <p v-if="from === to" class="mt-2 text-xs text-warn">« Depuis » et « Vers » sont identiques — choisissez deux références distinctes.</p>
      <p v-if="err" class="redline-error mt-2 rounded border border-warn/40 bg-warn/10 px-2 py-1 text-xs text-warn">{{ err }}</p>
      <button
        class="redline-go mt-4 block w-full rounded px-3 py-2 text-center text-sm text-white"
        :class="from === to ? 'cursor-not-allowed bg-line text-ink-soft' : 'bg-accent'"
        :disabled="from === to || busy"
        @click="download"
      >{{ busy ? "Génération…" : "Télécharger le redline" }}</button>
    </div>
  </div>

  <!-- Import Excel -->
  <div v-if="store.importOpen" class="absolute inset-0 z-40 bg-black/30" @click.self="store.importOpen = false">
    <div class="mx-auto mt-24 w-[440px] rounded border border-line bg-surface p-4 shadow-xl">
      <div class="flex items-center justify-between">
        <h2 class="text-sm font-semibold">Importer Excel (.xlsx)</h2>
        <button class="h-6 w-6 rounded text-ink-soft hover:bg-accent-soft" @click="store.importOpen = false">×</button>
      </div>
      <input
        type="file"
        accept=".xlsx"
        id="import-file"
        aria-label="Fichier Excel à importer"
        class="import-file mt-3 block w-full rounded border border-line bg-canvas px-2 py-2 text-sm"
        @change="onFile"
      />
      <label for="import-name" class="mt-2 block text-xs text-ink-soft">Nom de table</label>
      <input
        id="import-name"
        v-model="importName"
        class="import-name mt-1 h-8 w-full rounded border border-line bg-surface px-2 text-sm outline-none focus:border-accent"
        placeholder="ex. risques_fournisseurs"
      />
      <button class="import-submit mt-4 w-full rounded bg-accent px-3 py-2 text-sm text-white" @click="doImport">Importer</button>
      <p class="mt-2 text-xs text-ink-soft">Les objets importés apparaissent immédiatement, sans rechargement de page.</p>
    </div>
  </div>
</template>
