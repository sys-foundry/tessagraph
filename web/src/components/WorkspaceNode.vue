<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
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

defineEmits<{ (e: "hovered", id: string): void }>();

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
const hover = ref(false);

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
        v-if="can('author')"
        v-show="hover"
        class="wsadd mr-0.5 h-4 w-4 shrink-0 rounded text-[11px] leading-none text-accent hover:bg-accent-soft"
        title="Add a sub-workspace here"
        @click.stop="startCreate"
      >+</button>
      <button
        v-if="can('author')"
        class="foldx mr-1 h-4 w-4 shrink-0 rounded text-[10px] leading-none text-ink-soft hover:bg-warn/10 hover:text-warn"
        title="Remove — documents and sub-workspaces move up to the parent (never lost)"
        @click.stop="remove"
      >×</button>
    </div>
    <template v-if="open">
      <div v-for="d in node.docs.slice(0, shown)" :key="d" class="group flex items-center" :style="{ paddingLeft: padDocs }">
        <button
          class="docrow min-w-0 flex-1 truncate rounded py-0.5 pl-7 pr-1 text-left text-xs hover:bg-accent-soft"
          :class="{ 'bg-accent-soft font-medium text-accent': d === store.docId }"
          @click="openDoc(d)"
        >{{ d }} · {{ docTitle(d) }}</button>
        <select
          v-if="can('author')"
          aria-label="Move the document"
          class="docmove mr-1 h-5 w-20 shrink-0 rounded border border-line bg-surface text-[10px] text-ink-soft"
          :title="'Move ' + d"
          @click.stop
          @pointerenter="moving = d"
          @focus="moving = d"
          :value="node.id"
          @change="moveDoc(d, $event)"
        >
          <option value="">→ Unclassified</option>
          <option v-for="p in moving === d ? doctreePaths : own" :key="p.id" :value="p.id">→ {{ p.label }}</option>
        </select>
      </div>
      <button v-if="node.docs.length > shown" class="docmore pl-7 text-[11px] text-accent" @click="shown += DOCS_SHOWN">{{ node.docs.length - shown }} more…</button>
      <p v-if="node.docs.length === 0" class="py-0.5 text-[11px] text-ink-soft" :style="{ paddingLeft: `calc(${padDocs} + 28px)` }">empty</p>
      <div v-if="creating" class="flex items-center gap-1" :style="{ paddingLeft: padDocs }">
        <input
          v-model="newName"
          ref="newNameInput"
          aria-label="Sub-workspace name"
          class="folder-name h-6 min-w-0 flex-1 rounded border border-line bg-surface px-2 text-xs outline-none focus:border-accent"
          placeholder="sub-workspace name"
          @keydown.enter="createChild"
          @keydown.escape="creating = false"
          @blur="createChild"
        />
      </div>
      <!-- Recursion: sub-workspaces, indented one level. -->
      <WorkspaceNode v-for="c in node.children" :key="c.id" :node="c" :depth="depth + 1" @hovered="$emit('hovered', $event)" />
    </template>
  </div>
</template>
