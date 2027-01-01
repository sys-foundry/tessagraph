<script setup lang="ts">
import TypeIcon from "../components/TypeIcon.vue";
import { computed, ref, watch } from "vue";
import { goToItem, store, uidOf } from "../store";
import { api, type LinkedDto, type TraceCounts } from "../api";
import { count, kindLabel } from "../labels";
import { traceColumns } from "../trace";

/** Each item of a type, what it is linked to, and what is missing. */
const STEP = 200;
const kinds = computed(() => (store.boot?.kinds ?? []).filter((k) => traceColumns(k.kind, store.linkRels).length > 0));
const chosen = ref("requirement");
const kind = computed(() => (kinds.value.some((k) => k.kind === chosen.value) ? chosen.value : (kinds.value[0]?.kind ?? "")));
const onlyMissing = ref(false);

const columns = computed(() => traceColumns(kind.value, store.linkRels));
const table = ref<LinkedDto | null>(null);
const failed = ref("");
const reading = ref(false);
/** What the rows on screen answer to. */
let asked = "";
/** The server finds the rows: the project may be too large to be loaded. */
async function read(next = false): Promise<void> {
  const mine = ++run;
  const query = JSON.stringify([store.projectId, kind.value, columns.value, onlyMissing.value]);
  // Rows of another question are never shown, nor continued, under this one.
  if (query !== asked) table.value = null;
  asked = query;
  const former = next ? table.value : null;
  reading.value = true;
  failed.value = "";
  try {
    const page = await api.linked(kind.value, columns.value, onlyMissing.value, former?.items.length ?? 0, STEP);
    if (mine === run) table.value = { ...page, items: [...(former?.items ?? []), ...page.items] };
  } catch (err) {
    if (mine === run) failed.value = `The links cannot be read: ${err instanceof Error ? err.message : String(err)}`;
  }
  if (mine === run) reading.value = false;
}

const analysis = ref<TraceCounts | null>(null);
let run = 0;
watch(
  // A save reads the document again: its links may have changed.
  () => [store.projectId, store.doc, kind.value, columns.value.join(), onlyMissing.value],
  () => {
    if (kind.value) void read();
  },
  { immediate: true },
);
watch(
  () => [store.projectId, store.doc],
  async () => {
    const project = store.projectId;
    const answer = await api.trace().catch(() => null);
    if (project === store.projectId) analysis.value = answer;
  },
  { immediate: true },
);
</script>

<template>
  <div class="flex flex-col gap-4 px-6 py-8">
    <div>
      <h1 class="text-2xl font-semibold">Traceability</h1>
      <p class="mt-1 max-w-prose text-ink-soft">What each item is linked to, in either direction. What is missing is written in words.</p>
    </div>
    <div class="flex flex-wrap items-center gap-4 text-sm">
      <label class="flex items-center gap-2">Show <select v-model="chosen" class="tracekind field w-auto"><option v-for="k in kinds" :key="k.kind" :value="k.kind">{{ k.label }}</option></select></label>
      <label class="flex items-center gap-2"><input v-model="onlyMissing" type="checkbox" class="onlymissing h-4 w-4 accent-accent" /> Only what has a gap<template v-if="table"> ({{ table.missing }})</template></label>
      <p v-if="analysis" class="trace-sum text-ink-soft sm:ml-auto">{{ analysis.cycles ? count(analysis.cycles, "circular link") : "No circular link" }}, {{ count(analysis.orphans, "item") }} without any link</p>
    </div>
    <div class="overflow-x-auto rounded-md border border-line bg-surface">
      <table class="tracetable w-full border-collapse text-left text-sm">
        <thead><tr class="border-b border-line text-xs text-ink-soft"><th class="px-4 py-3 font-semibold"><span class="flex items-center gap-1.5"><TypeIcon :kind="kind" /> {{ kindLabel(kind) }}</span></th><th v-for="c in columns" :key="c" class="px-4 py-3 font-semibold"><span class="flex items-center gap-1.5"><TypeIcon :kind="c" /> {{ kindLabel(c) }}</span></th></tr></thead>
        <tbody>
          <tr v-for="r in table?.items ?? []" :key="r.id" class="border-b border-line align-top last:border-0">
            <td class="px-4 py-3"><button class="text-left font-medium hover:text-accent" @click="goToItem(r.id)"><span class="block text-xs font-normal text-ink-soft">{{ uidOf(r.id) }}</span>{{ r.title }}</button></td>
            <td v-for="c in columns" :key="c" class="px-4 py-3">
              <button v-for="o in r.linked.filter((l) => l.kind === c)" :key="o.id" class="mb-1 block text-left text-accent hover:underline" @click="goToItem(o.id)">{{ o.title }}</button>
              <span v-if="!r.linked.some((l) => l.kind === c)" class="gap text-warn">None yet</span>
            </td>
          </tr>
        </tbody>
      </table>
      <p v-if="failed" class="px-4 py-6 text-warn" role="alert">{{ failed }}</p>
      <p v-else-if="table?.items.length === 0" class="px-4 py-6 text-ink-soft">{{ onlyMissing ? "Nothing is missing here." : "No item of this type in the project." }}</p>
    </div>
    <button v-if="table && table.items.length < table.total" class="tracemore btn self-center" :disabled="reading" @click="read(true)">Show {{ Math.min(STEP, table.total - table.items.length) }} more of {{ table.total }}</button>
  </div>
</template>
