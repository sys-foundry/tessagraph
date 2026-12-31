<script setup lang="ts">
import { computed, reactive } from "vue";
import type { LinkType } from "../api";
import { admin, idFrom } from "./settings";
import Icon from "../components/Icon.vue";

const links = computed(() => admin.draft?.schema.links ?? []);
const types = computed(() => admin.draft?.schema.types ?? []);
const isNew = (l: LinkType): boolean => !admin.former?.schema.links.some((x) => x.id === l.id);
const names = (ids: string[]): string => (ids.length ? ids.map((id) => types.value.find((t) => t.id === id)?.label ?? id).join(", ") : "Any type");

const link = reactive({ label: "", from: "", to: "", why: "" });
function add(): void {
  const label = link.label.trim();
  link.why = !label ? "Give the link a name." : !link.from || !link.to ? "Choose the types at both ends." : "";
  if (link.why) return;
  links.value.push({ id: idFrom(label, links.value.map((l) => l.id)), label, inverse: "", from: [link.from], to: [link.to], cardinality: "many", help: "", required_from: [] });
  Object.assign(link, { label: "", from: "", to: "" });
}
function drop(l: LinkType): void {
  links.value.splice(links.value.indexOf(l), 1);
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <div class="overflow-x-auto rounded-md border border-line bg-surface">
      <table class="linktable w-full text-left text-sm">
        <thead><tr class="border-b border-line text-xs text-ink-soft"><th class="px-4 py-3 font-semibold">From</th><th class="px-4 py-3 font-semibold">Words shown</th><th class="px-4 py-3 font-semibold">To</th><th /></tr></thead>
        <tbody>
          <tr v-for="l in links" :key="l.id" class="border-b border-line last:border-0">
            <td class="px-4 py-2">{{ names(l.from) }}</td>
            <td class="px-4 py-2"><input v-model="l.label" class="linklabel field h-8 min-w-40" :aria-label="'Words shown for ' + l.id" /></td>
            <td class="px-4 py-2">{{ names(l.to) }}</td>
            <td class="px-4 py-2 text-right"><button v-if="isNew(l)" class="subbtn text-warn" @click="drop(l)">Remove</button></td>
          </tr>
        </tbody>
      </table>
    </div>
    <form class="flex flex-wrap items-end gap-2 text-sm" @submit.prevent="add">
      <label>From <select v-model="link.from" class="newlinkfrom field mt-1 w-44"><option v-for="t in types" :key="t.id" :value="t.id">{{ t.label }}</option></select></label>
      <label>New link <input v-model="link.label" class="newlinklabel field mt-1 w-48" placeholder="Refined by" /></label>
      <label>To <select v-model="link.to" class="newlinkto field mt-1 w-44"><option v-for="t in types" :key="t.id" :value="t.id">{{ t.label }}</option></select></label>
      <button type="submit" class="addlinktype btn"><Icon name="plus" :size="16" /> Add the link</button>
      <p v-if="link.why" class="w-full text-warn" role="alert">{{ link.why }}</p>
    </form>
  </div>
</template>
