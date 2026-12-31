<script setup lang="ts">
/** Line icons, 24 px grid. Always next to a text, or in a control that has a
 * label: hidden from screen readers. */
const PATHS = {
  home: "M4 11l8-7 8 7v9h-5v-6H9v6H4z",
  doc: "M7 3h7l4 4v14H7zM14 3v4h4M10 12h5M10 16h5",
  list: "M4 6h16M4 12h16M4 18h16",
  link: "M10 14a4 4 0 0 0 6 0l3-3a4 4 0 0 0-6-6l-1 1M14 10a4 4 0 0 0-6 0l-3 3a4 4 0 0 0 6 6l1-1",
  settings: "M4 7h9M17 7h3M4 17h3M11 17h9M15 5v4M9 15v4",
  search: "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM16 16l4 4",
  menu: "M4 6h16M4 12h10M4 18h16",
  panel: "M4 5h16v14H4zM15 5v14",
  split: "M4 5h16v14H4zM12 5v14",
  trash: "M5 7h14M10 7V4h4v3M7 7l1 13h8l1-13",
  plus: "M12 5v14M5 12h14",
  close: "M6 6l12 12M18 6L6 18",
  down: "M7 10l5 5 5-5",
  right: "M10 7l5 5-5 5",
} as const;
defineProps<{ name: keyof typeof PATHS; size?: number }>();
</script>

<template>
  <svg :width="size ?? 18" :height="size ?? 18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" class="shrink-0"><path :d="PATHS[name]" /></svg>
</template>
