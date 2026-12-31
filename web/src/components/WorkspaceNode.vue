<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import Icon from "./Icon.vue";
import {
  can,
  store,
  type DoctreeNode,
  doctreePaths,
  moveDocToNode,
  addWorkspaceNode,
  removeWorkspaceNode,
  openDoc,
  docTitle,
  DOCS_SHOWN,
  largeTree,
  nodeHolds,
} from "../store";

/** v0.1.8 — node of the Workspaces tree (RECURSIVE component): per-node
 * folding, "+" button on hover (create a sub-workspace), "×" button
 * (documents and sub-workspaces move up to the parent — never lost), and
 * a selector listing ALL the tree paths (`System`,
 * `System / Tests`, ...) to move a document anywhere. */
const props = defineProps<{ node: DoctreeNode; depth: number }>();

/** A large tree starts folded, but for the way to the open document. */
const open = ref(!largeTree.value || nodeHolds(props.node, store.docId));
watch(
  () => store.docId,
  (id) => {
    if (largeTree.value && nodeHolds(props.node, id)) open.value = true;
  },
);
const creating = ref(false);
const newName = ref("");
const newNameInput = ref<HTMLInputElement | null>(null);

const own = computed(() => doctreePaths.value.filter((p) => p.id === props.node.id));
/** Document whose list of workspaces is filled: one for every row would hold
 * documents times workspaces. */
const moving = ref("");
const shown = ref(DOCS_SHOWN);
const pad = computed(() => `${props.depth * 10}px`);
const padDocs = computed(() => `${(props.depth + 1) * 10}px`);

async function createChild(): Promise<void> {
  const name = newName.value.trim();
  creating.value = false;
  newName.value = "";
  if (!name) return;
  await addWorkspaceNode(props.node.id, name);
}

/** Files the document elsewhere; the list shows its place again if the
 * server refuses. */
async function moveDoc(docId: string, ev: Event): Promise<void> {
  const select = ev.target as HTMLSelectElement;
  if (!(await moveDocToNode(docId, select.value))) select.value = props.node.id;
}

function startCreate(): void {
  // The name is typed inside the workspace: it has to be open.
  open.value = true;
  creating.value = true;
  void nextTick(() => newNameInput.value?.focus());
}

function openText(id: string): void {
  store.gridScope = "doc";
  if (store.view === "home" || store.view === "trace") store.view = "document";
  if (id !== store.docId) void openDoc(id);
}

async function remove(): Promise<void> {
  await removeWorkspaceNode(props.node.id);
}
</script>

<template>
  <div class="wsnode">
    <div class="foldrow docline flex items-center rounded hover:bg-accent-soft" :style="{ paddingLeft: pad }">
      <button class="foldtoggle flex min-w-0 flex-1 items-center gap-1 px-2 py-1.5 text-left font-medium" :aria-expanded="open" @click="open = !open"><Icon :name="open ? 'down' : 'right'" :size="14" /><span class="truncate">{{ node.name }}</span></button>
      <span v-if="can('author')" class="doctools">
        <button class="wsadd rounded p-1 text-accent" :aria-label="'New folder in ' + node.name" title="New folder inside" @click="startCreate"><Icon name="plus" :size="15" /></button>
        <button class="foldx rounded p-1 text-ink-soft hover:text-warn" :aria-label="'Remove the folder ' + node.name" title="Remove the folder: its content moves up, nothing is lost" @click="remove"><Icon name="close" :size="15" /></button>
      </span>
    </div>
    <template v-if="open">
      <div v-for="d in node.docs.slice(0, shown)" :key="d" class="docline group flex items-center rounded hover:bg-accent-soft" :style="{ paddingLeft: padDocs }">
        <button class="docrow min-w-0 flex-1 truncate py-1.5 pl-5 pr-1 text-left" :class="{ 'font-medium text-accent': d === store.docId }" :title="d" @click="openText(d)">{{ docTitle(d) }}</button>
        <span v-if="can('author')" class="doctools">
          <select class="docmove h-6 w-20 rounded border border-line bg-surface text-xs" :aria-label="'Move ' + docTitle(d) + ' to a folder'" title="Move to a folder" :value="node.id" @pointerenter="moving = d" @focus="moving = d" @change="moveDoc(d, $event)">
            <option value="">No folder</option>
            <option v-for="p in moving === d ? doctreePaths : own" :key="p.id" :value="p.id">{{ p.label }}</option>
          </select>
        </span>
      </div>
      <button v-if="node.docs.length > shown" class="docmore py-1 text-accent" :style="{ paddingLeft: `calc(${padDocs} + 20px)` }" @click="shown += DOCS_SHOWN">{{ node.docs.length - shown }} more…</button>
      <p v-if="node.docs.length === 0 && node.children.length === 0 && !creating" class="py-1 text-ink-soft" :style="{ paddingLeft: `calc(${padDocs} + 20px)` }">Empty</p>
      <div v-if="creating" :style="{ paddingLeft: padDocs }">
        <input ref="newNameInput" v-model="newName" aria-label="Folder name" class="folder-name field h-8" placeholder="Folder name" @keydown.enter="createChild" @keydown.escape="creating = false" @blur="createChild" />
      </div>
      <!-- Folders inside this one, indented one level. -->
      <WorkspaceNode v-for="c in node.children" :key="c.id" :node="c" :depth="depth + 1" />
    </template>
  </div>
</template>

<style scoped>
.doctools {
  display: flex;
  align-items: center;
  opacity: 0;
  width: 0;
  overflow: hidden;
}
.docline:hover .doctools,
.docline:focus-within .doctools {
  opacity: 1;
  width: auto;
}
</style>
