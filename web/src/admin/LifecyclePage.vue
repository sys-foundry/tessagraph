<script setup lang="ts">
import { computed, ref } from "vue";
import type { Transitions } from "../api";
import { store } from "../store";
import { humanise } from "../labels";
import { admin } from "./settings";

/** Empty: the rules common to all types. */
const kind = ref("");
const statuses = computed(() => store.boot?.statuses ?? []);
const own = computed(() => !!kind.value && !!admin.draft!.own[kind.value]);
const map = computed<Transitions>(() => admin.draft!.own[kind.value] ?? admin.draft!.workflow);
const locked = computed(() => !!kind.value && !own.value);

function toggle(from: string, to: string, on: boolean): void {
  const now = map.value[from] ?? [];
  // In the order that the file had, so that a change undone is no change.
  const before = (kind.value ? admin.former!.own[kind.value] : admin.former!.workflow)?.[from] ?? [];
  const next = on ? [...now, to] : now.filter((s) => s !== to);
  const same = next.length === before.length && next.every((s) => before.includes(s));
  if (!same || before.length) map.value[from] = same ? [...before] : next;
  else delete map.value[from];
}

function separate(on: boolean): void {
  if (on) admin.draft!.own[kind.value] = JSON.parse(JSON.stringify(admin.former!.own[kind.value] ?? admin.draft!.workflow)) as Transitions;
  else delete admin.draft!.own[kind.value];
}
</script>

<template>
  <div class="flex flex-col gap-4">
    <div class="flex flex-wrap items-center gap-5 text-sm">
      <label class="flex items-center gap-2 whitespace-nowrap">Rules for
        <select v-model="kind" class="flowkind field w-auto">
          <option value="">All types</option>
          <option v-for="t in admin.former!.schema.types" :key="t.id" :value="t.id">{{ t.label }}</option>
        </select>
      </label>
      <label v-if="kind" class="flex items-center gap-2"><input type="checkbox" class="flowown h-4 w-4 accent-accent" :checked="own" @change="separate(($event.target as HTMLInputElement).checked)" /> Different rules for this type</label>
    </div>
    <div class="overflow-x-auto rounded-md border border-line bg-surface">
      <table class="flow w-full text-left text-sm">
        <thead><tr class="border-b border-line text-xs text-ink-soft"><th class="px-4 py-3 font-semibold">From … to</th><th v-for="s in statuses" :key="s" class="px-4 py-3 font-semibold">{{ humanise(s) }}</th></tr></thead>
        <tbody>
          <tr v-for="from in statuses" :key="from" class="border-b border-line last:border-0">
            <th scope="row" class="px-4 py-3 font-medium">{{ humanise(from) }}</th>
            <td v-for="to in statuses" :key="to" class="px-4 py-3">
              <span v-if="from === to" class="text-ink-soft" aria-hidden="true">—</span>
              <input v-else type="checkbox" class="h-4 w-4 accent-accent" :disabled="locked" :aria-label="`${humanise(from)} to ${humanise(to)}`" :checked="map[from]?.includes(to) ?? false" @change="toggle(from, to, ($event.target as HTMLInputElement).checked)" />
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <p v-if="locked" class="text-sm text-ink-soft">This type follows the rules common to all types.</p>
  </div>
</template>
