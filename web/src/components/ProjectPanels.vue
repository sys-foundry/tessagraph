<script setup lang="ts">
import { ref } from "vue";
import { store, doSwitchProject, loadProjects, saveNow, switchProject } from "../store";
import { api } from "../api";

const newName = ref("");
const newId = ref("");
const creating = ref(false);
const createErr = ref("");

// Slug without regex (S8786): linear scan, one dash per run of
// separators, leading and trailing dashes removed, 64 characters max.
function syncId(): void {
  let id = "";
  let prevSep = true; // also avoids a leading dash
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
  // The fields stay editable during the request: these are the ones sent.
  const id = newId.value;
  creating.value = true;
  createErr.value = "";
  try {
    await api.createProject(id, newName.value.trim());
    await loadProjects();
    store.projectModalOpen = false;
    switchProject(id);
  } catch (err) {
    createErr.value = err instanceof Error ? err.message : String(err);
  } finally {
    creating.value = false;
  }
}

/** Why "Save and switch" could not save. */
const notSaved = ref("");

type Choice = "save" | "discard" | "stay";
async function guard(choice: Choice): Promise<void> {
  const target = store.projectGuard?.target ?? "";
  notSaved.value = "";
  if (choice === "stay") {
    store.projectGuard = null;
    return;
  }
  // Edits that could not be saved keep the project, and the question, open.
  if (choice === "save" && !(await saveNow())) {
    notSaved.value = store.status;
    return;
  }
  if (store.projectGuard?.target === target) await doSwitchProject(target);
}
</script>

<template>
  <!-- v0.1.11 — project creation modal (+ Project, multi mode) -->
  <div
    v-if="store.projectModalOpen"
    class="projectmodal fixed inset-0 z-50 flex items-center justify-center bg-black/40"
    @click.self="store.projectModalOpen = false"
  >
    <div class="w-80 rounded-lg border border-line bg-surface p-4 shadow-xl">
      <h3 class="mb-2 text-sm font-semibold">New project</h3>
      <input
        v-model="newName"
        aria-label="Project name"
        class="projname mb-2 w-full rounded border border-line bg-canvas px-2 py-1 text-sm"
        placeholder="Project name"
        @input="syncId"
      />
      <input
        v-model="newId"
        aria-label="Identifier (slug)"
        class="projid mb-2 w-full rounded border border-line bg-canvas px-2 py-1 font-mono text-xs"
        placeholder="identifier (slug)"
      />
      <p v-if="createErr" class="projerr mb-2 text-xs text-red-500">{{ createErr }}</p>
      <div class="flex justify-end gap-2">
        <button class="projcancel rounded border border-line px-2 py-1 text-xs" @click="store.projectModalOpen = false">Cancel</button>
        <button
          class="projsubmit rounded bg-accent px-2 py-1 text-xs text-white"
          :disabled="creating || !newId || !newName.trim()"
          @click="submitProject"
        >Create</button>
      </div>
    </div>
  </div>
  <!-- v0.1.11 — PENDING guard on project switch -->
  <div v-if="store.projectGuard" class="guardmodal fixed inset-0 z-50 flex items-center justify-center bg-black/40">
    <div class="w-96 rounded-lg border border-line bg-surface p-4 shadow-xl">
      <h3 class="mb-2 text-sm font-semibold">Unsaved changes</h3>
      <p class="mb-3 text-xs text-ink-soft">Switching projects now would discard your edits. What do you want to do?</p>
      <p v-if="notSaved" class="guard-status mb-3 text-xs text-warn">{{ notSaved }}</p>
      <div class="flex flex-wrap justify-end gap-2">
        <button class="guard-save rounded bg-accent px-2 py-1 text-xs text-white" @click="guard('save')">Save and switch</button>
        <button class="guard-discard rounded border border-line px-2 py-1 text-xs" @click="guard('discard')">Discard changes</button>
        <button class="guard-stay rounded border border-line px-2 py-1 text-xs" @click="guard('stay')">Stay here</button>
      </div>
    </div>
  </div>
</template>
