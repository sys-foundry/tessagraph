<script setup lang="ts">
import { computed } from "vue";
import { drawing, iconOf } from "../icons";
import { store } from "../store";

/** Icon of an item type: the one chosen in the administration. Always next to
 * the name of the type or of an item, so hidden from screen readers. `icon`: a
 * choice that is not saved yet. */
const props = defineProps<{ kind: string; icon?: string; size?: number }>();
const path = computed(() => drawing(iconOf(props.kind, props.icon ?? store.boot?.kinds.find((k) => k.kind === props.kind)?.icon)));
</script>

<template>
  <svg :width="size ?? 16" :height="size ?? 16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" class="typeicon shrink-0"><path :d="path" /></svg>
</template>
