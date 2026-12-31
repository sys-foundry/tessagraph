<script setup lang="ts">
import { ref } from "vue";
import { api } from "../api";
import { doSwitchProject, loadProjects, pendingCount, store } from "../store";
import { changes } from "./settings";
import Icon from "../components/Icon.vue";

const why = ref("");

/** The folder is renamed, not erased: a wrong click can be undone by hand. */
async function remove(id: string, name: string): Promise<void> {
  why.value = "";
  if (window.prompt(`“${name}” will no longer be shown to anyone. Its folder stays on the server, renamed ${id}.deleted-…\n\nType ${id} to confirm.`)?.trim() !== id) return;
  try {
    await api.deleteProject(id);
    await loadProjects();
    const next = store.projects[0];
    if (id === store.projectId && next) await doSwitchProject(next.id);
  } catch (err) {
    why.value = err instanceof Error ? err.message : String(err);
  }
}

function create(): void {
  why.value = changes.value.length ? "Apply or cancel your changes first." : pendingCount.value ? "Save your changes in the documents first." : "";
  if (why.value) return;
  store.adminOpen = false;
  store.projectModalOpen = true;
}
</script>

<template>
  <div class="flex flex-col gap-4">
    <ul class="divide-y divide-line rounded-md border border-line bg-surface">
      <li v-for="p in store.projects" :key="p.id" class="projectline flex items-center gap-3 px-4 py-3">
        <strong>{{ p.name }}</strong><span class="text-sm text-ink-soft">{{ p.id }}{{ p.id === store.projectId ? ", open" : "" }}</span>
        <button v-if="store.projects.length > 1" class="delproject subbtn ml-auto text-warn" @click="remove(p.id, p.name)">Delete…</button>
      </li>
    </ul>
    <button class="newproject btn self-start" @click="create"><Icon name="plus" :size="16" /> New project</button>
    <p v-if="why" class="text-sm text-warn" role="alert">{{ why }}</p>
  </div>
</template>
