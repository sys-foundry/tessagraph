<script setup lang="ts">
import { computed, onMounted } from "vue";
import { openDoc, refreshCounts, showItems, store } from "../store";
import { count, kindLabel } from "../labels";
import Icon from "../components/Icon.vue";
import TypeIcon from "../components/TypeIcon.vue";

/** Where to start: the last document, what is waiting, and the types. */
const SHOWN = 20;
const others = computed(() => (store.boot?.docs ?? []).filter((d) => d.id !== store.docId));
const kinds = computed(() => Object.entries(store.boot?.kind_counts ?? {}).filter(([, n]) => n > 0));
const waiting = computed(() => {
  const n = (status: string): number => store.boot?.by_status[status] ?? 0;
  return [
    { status: "draft", label: "Items still in draft", n: n("draft") },
    { status: "in_review", label: "Items waiting for a review", n: n("in_review") },
  ];
});

onMounted(refreshCounts);

function resume(id: string): void {
  store.gridScope = "doc";
  store.view = "document";
  if (id !== store.docId) void openDoc(id);
}
</script>

<template>
  <div class="mx-auto flex max-w-4xl flex-col gap-8 px-6 py-10">
    <h1 class="text-3xl font-semibold">What would you like to do?</h1>
    <section v-if="store.doc" class="flex flex-col gap-3">
      <h2 class="text-lg font-semibold">Go on with a document</h2>
      <button class="resume flex items-center gap-4 rounded-md border border-line bg-surface p-4 text-left hover:border-accent" @click="resume(store.docId)">
        <Icon name="doc" :size="22" />
        <span><strong class="block">{{ store.doc.title }}</strong><span class="text-sm text-ink-soft">The last one you opened</span></span>
      </button>
      <div class="grid gap-2 sm:grid-cols-2">
        <button v-for="d in others.slice(0, SHOWN)" :key="d.id" class="flex items-center gap-3 rounded-md border border-line bg-surface px-4 py-3 text-left hover:border-accent" @click="resume(d.id)"><Icon name="doc" /> {{ d.title }}</button>
      </div>
      <button v-if="others.length > SHOWN" class="alldocs btn self-start" @click="store.searchOpen = true">Find one of the {{ count(others.length - SHOWN, "other document") }}</button>
    </section>
    <section class="flex flex-col gap-2">
      <h2 class="mb-1 text-lg font-semibold">To deal with</h2>
      <button v-for="w in waiting" :key="w.status" class="waiting flex justify-between rounded-md border border-line bg-surface px-4 py-3 text-left hover:border-accent" @click="showItems('', w.status)">{{ w.label }} <strong>{{ w.n }}</strong></button>
      <button class="flex justify-between rounded-md border border-line bg-surface px-4 py-3 text-left hover:border-accent" @click="store.view = 'trace'">See what is not covered yet <Icon name="right" /></button>
    </section>
    <section v-if="kinds.length" class="flex flex-col gap-3">
      <h2 class="text-lg font-semibold">Browse by type</h2>
      <div class="flex flex-wrap gap-2">
        <button v-for="[kind, n] in kinds" :key="kind" class="kindrow btn" :aria-label="`${kindLabel(kind)}, ${count(n, 'item')}`" @click="showItems(kind)"><TypeIcon :kind="kind" /> {{ kindLabel(kind) }} <span class="text-ink-soft">{{ n }}</span></button>
      </div>
    </section>
  </div>
</template>
