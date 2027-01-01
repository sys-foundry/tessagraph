<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { count } from "../labels";
import { DEFAULT_ICON, drawing, findIcons, iconOf, known } from "../icons";

/** Choice of the icon of a type, in the whole library. */
const props = defineProps<{ kind: string; label: string }>();
const icon = defineModel<string>({ required: true });
const emit = defineEmits<{ close: [] }>();

const STEP = 96;
const q = ref("");
const found = ref<string[]>([]);
const shown = ref(STEP);
const why = ref("");
const input = ref<HTMLInputElement | null>(null);
let run = 0;

watch(q, async () => {
  const mine = ++run;
  try {
    // Before anything is typed: what an engineering project often needs.
    const names = q.value.trim() ? await findIcons(q.value) : USUAL;
    if (mine !== run) return;
    found.value = names;
    shown.value = STEP;
    why.value = "";
  } catch {
    if (mine !== run) return;
    found.value = [];
    why.value = "The icons cannot be read. Try again.";
  }
}, { immediate: true });
onMounted(() => input.value?.focus());

const now = computed(() => iconOf(props.kind, icon.value));
function choose(name: string): void {
  icon.value = name;
  emit("close");
}
</script>

<script lang="ts">
const USUAL = [
  "file-description", "file-text", "list-check", "checklist", "clipboard-check", "target", "flag", "bulb",
  "sitemap", "hierarchy", "topology-star", "box", "cube", "puzzle", "cpu", "wave-sine",
  "test-pipe", "flask", "microscope", "ruler", "gauge", "activity", "alert-triangle", "shield",
  "shield-check", "lock", "bug", "tool", "settings", "replace", "git-pull-request", "refresh",
  "book", "school", "certificate", "gavel", "user", "users", "calendar", "link",
  "code", "database", "cloud", "device-desktop", "plug", "battery", "car", "plane",
];
</script>

<template>
  <div class="iconpicker flex max-w-2xl flex-col gap-3 rounded-md border border-line bg-surface p-4" role="group" :aria-label="'Icon of ' + label" @keydown.escape.stop="emit('close')">
    <div class="flex flex-wrap items-center gap-2">
      <input ref="input" v-model="q" type="search" class="iconsearch field max-w-xs" aria-label="Find an icon" placeholder="Find an icon: car, test, lock…" />
      <button v-if="icon" type="button" class="iconreset btn" @click="choose('')">Put back the usual one</button>
      <button type="button" class="iconclose btn ml-auto" @click="emit('close')">Close</button>
    </div>
    <p v-if="icon && !known(icon)" class="text-sm text-warn">“{{ icon }}” is not in this library: the icon “{{ DEFAULT_ICON }}” is shown instead.</p>
    <p v-if="why" class="text-sm text-warn" role="alert">{{ why }}</p>
    <div class="grid max-h-64 grid-cols-[repeat(auto-fill,minmax(2.75rem,1fr))] gap-1 overflow-auto">
      <button v-for="name in found.slice(0, shown)" :key="name" type="button" class="iconchoice flex h-11 items-center justify-center rounded-md border hover:bg-accent-soft" :class="name === now ? 'border-accent bg-accent-soft text-accent' : 'border-transparent'" :title="name" :aria-label="name" :aria-pressed="name === now" @click="choose(name)">
        <svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path :d="drawing(name)" /></svg>
      </button>
    </div>
    <p v-if="!why" class="iconcount text-xs text-ink-soft" role="status">{{ !q.trim() ? "Often used. Type a word, in English, to search the whole library." : found.length ? count(found.length, "icon") : "No icon has this name. Try another word." }}</p>
    <button v-if="found.length > shown" type="button" class="moreicons btn self-start" @click="shown += STEP">Show more</button>
  </div>
</template>
