<script setup lang="ts">
import { ref } from "vue";
import { store, doSwitchProject, saveNow, cancelPending } from "../store";
import { api } from "../api";

const newName = ref("");
const newId = ref("");
const creating = ref(false);
const createErr = ref("");

// Slug sans regex (S8786) : parcours linéaire, un tiret par série de
// séparateurs, tirets de tête et de queue retirés, 64 caractères max.
function syncId(): void {
  let id = "";
  let prevSep = true; // évite aussi un tiret en tête
  for (const ch of newName.value.toLowerCase()) {
    const alnum = (ch >= "a" && ch <= "z") || (ch >= "0" && ch <= "9");
    if (alnum) {
      id += ch;
      prevSep = false;
    } else if (!prevSep) {
      id += "-";
      prevSep = true;
    }
  }
  if (id.endsWith("-")) id = id.slice(0, -1);
  newId.value = id.slice(0, 64);
}

async function submitProject(): Promise<void> {
  creating.value = true;
  createErr.value = "";
  try {
    await api.createProject(newId.value, newName.value.trim());
    store.projectModalOpen = false;
    await doSwitchProject(newId.value);
  } catch (err) {
    createErr.value = err instanceof Error ? err.message : String(err);
  } finally {
    creating.value = false;
  }
}

type Choice = "save" | "discard" | "stay";
function guard(choice: Choice): void {
  const target = store.projectGuard?.target ?? "";
  if (choice === "stay") {
    store.projectGuard = null;
    return;
  }
  if (choice === "save") {
    void saveNow().then(() => doSwitchProject(target));
    return;
  }
  cancelPending();
  void doSwitchProject(target);
}
</script>

<template>
  <!-- v0.1.11 — modale de création de projet (+ Projet, mode multi) -->
  <div
    v-if="store.projectModalOpen"
    class="projectmodal fixed inset-0 z-50 flex items-center justify-center bg-black/40"
    @click.self="store.projectModalOpen = false"
  >
    <div class="w-80 rounded-lg border border-line bg-surface p-4 shadow-xl">
      <h3 class="mb-2 text-sm font-semibold">Nouveau projet</h3>
      <input
        v-model="newName"
        aria-label="Nom du projet"
        class="projname mb-2 w-full rounded border border-line bg-canvas px-2 py-1 text-sm"
        placeholder="Nom du projet"
        @input="syncId"
      />
      <input
        v-model="newId"
        aria-label="Identifiant (slug)"
        class="projid mb-2 w-full rounded border border-line bg-canvas px-2 py-1 font-mono text-xs"
        placeholder="identifiant (slug)"
      />
      <p v-if="createErr" class="projerr mb-2 text-xs text-red-500">{{ createErr }}</p>
      <div class="flex justify-end gap-2">
        <button class="projcancel rounded border border-line px-2 py-1 text-xs" @click="store.projectModalOpen = false">Annuler</button>
        <button
          class="projsubmit rounded bg-accent px-2 py-1 text-xs text-white"
          :disabled="creating || !newId || !newName.trim()"
          @click="submitProject"
        >Créer</button>
      </div>
    </div>
  </div>
  <!-- v0.1.11 — garde-fou PENDING au changement de projet -->
  <div v-if="store.projectGuard" class="guardmodal fixed inset-0 z-50 flex items-center justify-center bg-black/40">
    <div class="w-96 rounded-lg border border-line bg-surface p-4 shadow-xl">
      <h3 class="mb-2 text-sm font-semibold">Modifications non enregistrées</h3>
      <p class="mb-3 text-xs text-ink-soft">Changer de projet maintenant perdrait vos éditions. Que faire ?</p>
      <div class="flex flex-wrap justify-end gap-2">
        <button class="guard-save rounded bg-accent px-2 py-1 text-xs text-white" @click="guard('save')">Enregistrer et changer</button>
        <button class="guard-discard rounded border border-line px-2 py-1 text-xs" @click="guard('discard')">Annuler les modifications</button>
        <button class="guard-stay rounded border border-line px-2 py-1 text-xs" @click="guard('stay')">Rester ici</button>
      </div>
    </div>
  </div>
</template>
