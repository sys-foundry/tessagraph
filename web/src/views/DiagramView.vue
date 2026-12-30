<script setup lang="ts">
import { computed, ref } from "vue";
import { store } from "../store";
import { api } from "../api";

const props = defineProps<{ side?: "main" | "second" }>();

const panning = ref({ down: false, x: 0, y: 0, ox: 0, oy: 0 });
const offset = ref({ x: 0, y: 0 });

const docId = computed(() => (props.side === "second" ? store.split.docId : store.docId));

const svgUrl = computed(() => {
  void store.folio;
  void store.paper;
  return api.diagramSvgUrl(docId.value);
});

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
  <div class="h-full overflow-hidden bg-canvas" @mousedown="down" @mousemove="move" @mouseup="up" @mouseleave="up">
    <div
      class="origin-top-left"
      :style="{ transform: `translate(${offset.x}px, ${offset.y}px) scale(${store.zoom})` }"
    >
      <img :src="svgUrl" :alt="'Diagrams ' + docId" class="max-w-none select-none" draggable="false" />
    </div>
  </div>
</template>
