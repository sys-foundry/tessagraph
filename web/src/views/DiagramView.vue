<script setup lang="ts">
import Icon from "../components/Icon.vue";
import { computed, ref, watch } from "vue";
import { store } from "../store";
import { api } from "../api";

const props = defineProps<{ side?: "main" | "second" }>();

const panning = ref({ down: false, x: 0, y: 0, ox: 0, oy: 0 });
const offset = ref({ x: 0, y: 0 });

const docId = computed(() => (props.side === "second" ? store.split.docId : store.docId));

/** The panel's own state: main and secondary panels turn separately. */
const panel = computed(() => (props.side === "second" ? store.split : store));
const folios = ref(1);
/** Changes when the items do: the drawing is asked again after a save. */
const drawn = ref(0);

const svgUrl = computed(() => `${api.diagramSvgUrl(docId.value, panel.value.folio + 1)}&v=${drawn.value}`);

function turn(step: number): void {
  panel.value.folio = Math.min(Math.max(panel.value.folio + step, 0), folios.value - 1);
}
function zoom(factor: number): void {
  store.zoom = Math.min(Math.max(store.zoom * factor, 0.25), 4);
}
function reset(): void {
  store.zoom = 1;
  offset.value = { x: 0, y: 0 };
}

let countRun = 0;
watch(
  () => [store.projectId, docId.value, store.doc],
  async () => {
    drawn.value++;
    const run = ++countRun;
    if (!docId.value) return;
    const n = await api.diagramFolios(docId.value).catch(() => 1);
    if (run !== countRun) return;
    folios.value = n;
    turn(0);
  },
  { immediate: true },
);

function down(e: MouseEvent): void {
  panning.value = { down: true, x: e.clientX, y: e.clientY, ox: offset.value.x, oy: offset.value.y };
}
function move(e: MouseEvent): void {
  if (!panning.value.down) return;
  offset.value = {
    x: panning.value.ox + (e.clientX - panning.value.x),
    y: panning.value.oy + (e.clientY - panning.value.y),
  };
}
function up(): void {
  panning.value.down = false;
}
</script>

<template>
  <div class="flex h-full flex-col">
    <div class="diagtools flex shrink-0 items-center gap-1 border-b border-line bg-surface px-2 py-1 text-xs text-ink-soft">
      <button class="folio-prev flex h-6 w-6 items-center justify-center rounded hover:bg-accent-soft disabled:opacity-40" title="Previous folio" aria-label="Previous folio" :disabled="panel.folio === 0" @click="turn(-1)"><Icon name="left" :size="15" /></button>
      <span class="folio-no">Folio {{ panel.folio + 1 }} / {{ folios }}</span>
      <button class="folio-next flex h-6 w-6 items-center justify-center rounded hover:bg-accent-soft disabled:opacity-40" title="Next folio" aria-label="Next folio" :disabled="panel.folio >= folios - 1" @click="turn(1)"><Icon name="right" :size="15" /></button>
      <button class="zoom-out ml-auto flex h-6 w-6 items-center justify-center rounded hover:bg-accent-soft" title="Zoom out" aria-label="Zoom out" @click="zoom(1 / 1.25)"><Icon name="minus" :size="15" /></button>
      <button class="zoom-reset h-6 rounded px-1 hover:bg-accent-soft" title="Actual size" @click="reset">{{ Math.round(store.zoom * 100) }} %</button>
      <button class="zoom-in flex h-6 w-6 items-center justify-center rounded hover:bg-accent-soft" title="Zoom in" aria-label="Zoom in" @click="zoom(1.25)"><Icon name="plus" :size="15" /></button>
    </div>
  <div class="min-h-0 flex-1 overflow-hidden bg-canvas" @mousedown="down" @mousemove="move" @mouseup="up" @mouseleave="up">
    <div
      class="origin-top-left"
      :style="{ transform: `translate(${offset.x}px, ${offset.y}px) scale(${store.zoom})` }"
    >
      <img :src="svgUrl" :alt="'Diagrams ' + docId" class="max-w-none select-none" draggable="false" />
    </div>
  </div>
  </div>
</template>
