<script setup lang="ts">
import { nextTick, ref, watch } from "vue";
import { store } from "../store";
import Icon from "./Icon.vue";

const close = ref<HTMLButtonElement | null>(null);
watch(
  () => store.helpOpen,
  (open) => open && void nextTick(() => close.value?.focus()),
);
const KEYS = [
  ["Ctrl K", "Search, or go to a document"],
  ["Ctrl S", "Save"],
  ["Alt S", "Show two documents side by side"],
  ["Esc", "Close what is open"],
];
</script>

<template>
  <div v-if="store.helpOpen" class="fixed inset-0 z-50 flex justify-end bg-black/30" @click.self="store.helpOpen = false" @keydown.escape="store.helpOpen = false">
    <div role="dialog" aria-modal="true" aria-labelledby="help-title" class="help flex w-full max-w-md flex-col gap-5 overflow-auto bg-surface p-6 text-sm">
      <div class="flex items-center justify-between">
        <h2 id="help-title" class="text-xl font-semibold">Getting around</h2>
        <button ref="close" class="btn px-2" aria-label="Close the help" @click="store.helpOpen = false"><Icon name="close" /></button>
      </div>
      <section>
        <h3 class="font-semibold">Write</h3>
        <p class="mt-1 text-ink-soft">Open a document in the menu and click in the text. Your changes stay on this page until you save them.</p>
      </section>
      <section>
        <h3 class="font-semibold">Find</h3>
        <p class="mt-1 text-ink-soft">The search looks in the titles and in the texts of the whole project. The outline on the left goes straight to a part of the document.</p>
      </section>
      <section>
        <h3 class="font-semibold">Check</h3>
        <p class="mt-1 text-ink-soft">Traceability shows what realises and what verifies each item, and what is missing.</p>
      </section>
      <section>
        <h3 class="font-semibold">Keyboard</h3>
        <dl class="mt-1 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5">
          <template v-for="[key, use] in KEYS" :key="key"><dt><kbd class="rounded border border-line bg-canvas px-1.5 py-0.5 text-xs">{{ key }}</kbd></dt><dd class="text-ink-soft">{{ use }}</dd></template>
        </dl>
      </section>
      <a class="text-accent underline" href="https://github.com/sys-foundry/tessagraph/blob/main/docs/user-manual.md" target="_blank" rel="noopener">Open the user manual</a>
    </div>
  </div>
</template>
