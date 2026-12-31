<script setup lang="ts">
import { computed } from "vue";
import { store } from "../store";
import { count } from "../labels";
import { admin } from "./settings";

const rows = computed(() => [
  ["Tessagraph", `Version ${admin.info?.version ?? ""}`],
  ["This project", `${count(store.boot?.total ?? 0, "item")}, ${count(store.boot?.docs.length ?? 0, "document")}`],
  ["Where the content is", "In the git repository of the project, as text files"],
  ["What to back up", "The git repository, and the file .tessagraph/index.sqlite, which holds the comments, the approvals and the history"],
]);
</script>

<template>
  <dl class="serverfacts divide-y divide-line rounded-md border border-line bg-surface text-sm">
    <div v-for="[what, value] in rows" :key="what" class="grid gap-1 px-4 py-3 sm:grid-cols-[14rem_1fr]"><dt class="font-medium">{{ what }}</dt><dd>{{ value }}</dd></div>
  </dl>
</template>
