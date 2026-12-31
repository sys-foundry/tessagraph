<script setup lang="ts">
import Icon from "./Icon.vue";
import { store, openDoc, openSplitDoc, type ViewName } from "../store";

/** Mini header of a panel (main or split-secondary):
 * document selector + view selector + close button (secondary). */
const props = defineProps<{ side: "main" | "second" }>();
const emit = defineEmits<{ close: [] }>();

const views: { id: ViewName; label: string }[] = [
  { id: "document", label: "Text" },
  { id: "grid", label: "Table" },
  { id: "diagram", label: "Diagram" },
];

function onDoc(e: Event): void {
  const id = (e.target as HTMLSelectElement).value;
  if (!id) return;
  if (props.side === "main") {
    if (id !== store.docId) void openDoc(id);
  } else if (id !== store.split.docId) {
    void openSplitDoc(id);
  }
}

function onView(e: Event): void {
  const v = (e.target as HTMLSelectElement).value as ViewName;
  if (props.side === "main") store.view = v;
  else store.split.view = v;
}
</script>

<template>
  <div class="flex h-11 shrink-0 items-center gap-2 border-b border-line bg-surface px-2 text-xs text-ink-soft">
    <span class="w-4 text-center font-semibold" :class="side === 'main' ? 'text-accent' : ''">{{ side === "main" ? "A" : "B" }}</span>
    <select
      aria-label="Document"
      class="h-8 min-w-0 rounded-md border border-line bg-surface px-2 text-sm"
      :value="side === 'main' ? store.docId : store.split.docId"
      :class="side === 'second' ? 'panel-doc' : ''"
      @change="onDoc"
    >
      <option v-for="d in store.boot?.docs ?? []" :key="d.id" :value="d.id">{{ d.title }}</option>
    </select>
    <select
      aria-label="View"
      class="h-8 min-w-0 rounded-md border border-line bg-surface px-2 text-sm"
      :value="side === 'main' ? store.view : store.split.view"
      @change="onView"
    >
      <option v-for="v in views" :key="v.id" :value="v.id">{{ v.label }}</option>
    </select>
    <button
      v-if="side === 'second'"
      class="ml-auto flex h-6 w-6 items-center justify-center rounded text-ink-soft hover:bg-accent-soft"
      title="Close the split"
      aria-label="Close the split"
      @click="emit('close')"
    ><Icon name="close" :size="15" /></button>
  </div>
</template>
