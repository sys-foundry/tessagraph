<script setup lang="ts">
import { store, refreshDoc, refreshSplit, type ViewName } from "../store";

/** Mini-en-tête d'un panneau (principal ou secondaire du split) :
 * sélecteur de document + sélecteur de vue + fermeture (secondaire). */
const props = defineProps<{ side: "main" | "second" }>();
const emit = defineEmits<{ close: [] }>();

const views: { id: ViewName; label: string }[] = [
  { id: "document", label: "Document" },
  { id: "grid", label: "Grille" },
  { id: "diagram", label: "Schémas" },
];

function onDoc(e: Event): void {
  const id = (e.target as HTMLSelectElement).value;
  if (!id) return;
  if (props.side === "main") {
    if (id === store.docId) return;
    store.docId = id;
    store.selectedId = null;
    store.folio = 0;
    void refreshDoc();
  } else {
    if (id === store.split.docId) return;
    store.split.docId = id;
    store.split.selectedId = null;
    store.split.folio = 0;
    void refreshSplit();
  }
}

function onView(e: Event): void {
  const v = (e.target as HTMLSelectElement).value as ViewName;
  if (props.side === "main") store.view = v;
  else store.split.view = v;
}
</script>

<template>
  <div class="flex h-8 shrink-0 items-center gap-2 border-b border-line bg-surface px-2 text-xs text-ink-soft">
    <span class="w-4 text-center font-semibold" :class="side === 'main' ? 'text-accent' : ''">{{ side === "main" ? "A" : "B" }}</span>
    <select
      aria-label="Document"
      class="h-6 rounded border border-line bg-surface px-1"
      :value="side === 'main' ? store.docId : store.split.docId"
      :class="side === 'second' ? 'panel-doc' : ''"
      @change="onDoc"
    >
      <option v-for="d in store.boot?.docs ?? []" :key="d.id" :value="d.id">{{ d.id }}</option>
    </select>
    <select
      aria-label="Vue"
      class="h-6 rounded border border-line bg-surface px-1"
      :value="side === 'main' ? store.view : store.split.view"
      @change="onView"
    >
      <option v-for="v in views" :key="v.id" :value="v.id">{{ v.label }}</option>
    </select>
    <button
      v-if="side === 'second'"
      class="ml-auto h-6 w-6 rounded text-ink-soft hover:bg-accent-soft"
      title="Fermer le split"
      @click="emit('close')"
    >×</button>
  </div>
</template>
