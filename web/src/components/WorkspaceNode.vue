<script setup lang="ts">
import { computed, nextTick, ref } from "vue";
import {
  store,
  type DoctreeNode,
  doctreePaths,
  moveDocToNode,
  addWorkspaceNode,
  removeWorkspaceNode,
  openDoc,
  docTitle,
} from "../store";

/** v0.1.8 — nœud de l'arbre Workspaces (composant RÉCURSIF) : pliage par
 * nœud, bouton « + » au survol (créer un sous-espace), bouton « × »
 * (documents et sous-espaces remontent au parent — jamais perdus), et
 * sélecteur → listant TOUS les chemins de l'arbre (`Système`,
 * `Système / Tests`, …) pour déplacer un document n'importe où. */
const props = defineProps<{ node: DoctreeNode; depth: number }>();

defineEmits<{ (e: "hovered", id: string): void }>();

const open = ref(true);
const creating = ref(false);
const newName = ref("");
const newNameInput = ref<HTMLInputElement | null>(null);
const hover = ref(false);

const paths = computed(() => doctreePaths());
const pad = computed(() => `${props.depth * 10}px`);
const padDocs = computed(() => `${(props.depth + 1) * 10}px`);

async function createChild(): Promise<void> {
  const name = newName.value.trim();
  creating.value = false;
  newName.value = "";
  if (!name) return;
  await addWorkspaceNode(props.node.id, name);
  open.value = true;
}

function startCreate(): void {
  creating.value = true;
  void nextTick(() => newNameInput.value?.focus());
}

async function remove(): Promise<void> {
  await removeWorkspaceNode(props.node.id);
}
</script>

<template>
  <div class="wsnode">
    <div
      class="foldrow flex w-full items-center rounded hover:bg-accent-soft"
      :style="{ paddingLeft: pad }"
      @mouseenter="hover = true; $emit('hovered', node.id)"
      @mouseleave="hover = false"
    >
      <span class="foldtoggle flex min-w-0 flex-1 cursor-pointer items-center gap-1 px-2 py-1" @click="open = !open">
        <span class="text-[10px] text-ink-soft">{{ open ? "▾" : "▸" }}</span>
        <span class="truncate text-[13px] font-medium">{{ node.name }}</span>
      </span>
      <button
        v-show="hover"
        class="wsadd mr-0.5 h-4 w-4 shrink-0 rounded text-[11px] leading-none text-accent hover:bg-accent-soft"
        title="Ajouter un sous-espace ici"
        @click.stop="startCreate"
      >+</button>
      <button
        class="foldx mr-1 h-4 w-4 shrink-0 rounded text-[10px] leading-none text-ink-soft hover:bg-warn/10 hover:text-warn"
        title="Supprimer — documents et sous-espaces remontent au parent (jamais perdus)"
        @click.stop="remove"
      >×</button>
    </div>
    <template v-if="open">
      <div v-for="d in node.docs" :key="d" class="group flex items-center" :style="{ paddingLeft: padDocs }">
        <button
          class="docrow min-w-0 flex-1 truncate rounded py-0.5 pl-7 pr-1 text-left text-xs hover:bg-accent-soft"
          :class="{ 'bg-accent-soft font-medium text-accent': d === store.docId }"
          @click="openDoc(d)"
        >{{ d }} · {{ docTitle(d) }}</button>
        <select
          aria-label="Déplacer le document"
          class="docmove mr-1 h-5 w-20 shrink-0 rounded border border-line bg-surface text-[10px] text-ink-soft"
          :title="'Déplacer ' + d"
          @click.stop
          @change="moveDocToNode(d, ($event.target as HTMLSelectElement).value)"
        >
          <option value="">→ Non classés</option>
          <option v-for="p in paths" :key="p.id" :value="p.id">→ {{ p.label }}</option>
        </select>
      </div>
      <p v-if="node.docs.length === 0" class="py-0.5 text-[11px] text-ink-soft" :style="{ paddingLeft: `calc(${padDocs} + 28px)` }">vide</p>
      <div v-if="creating" class="flex items-center gap-1" :style="{ paddingLeft: padDocs }">
        <input
          v-model="newName"
          ref="newNameInput"
          aria-label="Nom du sous-espace"
          class="folder-name h-6 min-w-0 flex-1 rounded border border-line bg-surface px-2 text-xs outline-none focus:border-accent"
          placeholder="nom du sous-espace"
          @keydown.enter="createChild"
          @keydown.escape="creating = false"
          @blur="createChild"
        />
      </div>
      <!-- Récursion : sous-espaces, indentés d'un cran. -->
      <WorkspaceNode v-for="c in node.children" :key="c.id" :node="c" :depth="depth + 1" @hovered="$emit('hovered', $event)" />
    </template>
  </div>
</template>
