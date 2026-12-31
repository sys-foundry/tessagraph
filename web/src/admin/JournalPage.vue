<script setup lang="ts">
import { computed, onMounted, reactive, ref } from "vue";
import { accountsApi, type JournalQuery, type JournalRowDto } from "../api";
import { count } from "../labels";
import { attempts, moment } from "./attempt";

const PAGE = 100;
const rows = ref<JournalRowDto[]>([]);
const loaded = ref(false);
const more = ref(false);
const asked = reactive({ actor: "", project: "" });
/** The question whose answer is on screen. */
const shown = ref<JournalQuery>({});
const verdict = ref<{ entries: number; last_hash: string; broken_at: number | null } | null>(null);
const { state, attempt } = attempts();
const csv = computed(() => accountsApi.journalCsvUrl(shown.value));

const search = (): Promise<boolean> =>
  attempt(async () => {
    const query = { actor: asked.actor.trim(), project: asked.project.trim() };
    const page = await accountsApi.journal(query);
    shown.value = query;
    rows.value = page;
    more.value = page.length === PAGE;
    loaded.value = true;
  });
const older = (): Promise<boolean> =>
  attempt(async () => {
    const page = await accountsApi.journal({ ...shown.value, before: rows.value.at(-1)?.seq ?? 0 });
    rows.value.push(...page);
    more.value = page.length === PAGE;
  });
const verify = (): Promise<boolean> => attempt(async () => void (verdict.value = await accountsApi.verifyJournal()));
onMounted(search);

/** The changes in a project keep the answer of the server, as a number. */
function result(outcome: string): string {
  if (outcome === "ok" || outcome.startsWith("2")) return "Done";
  return outcome === "refused" || outcome === "403" ? "Refused" : `Failed (${outcome})`;
}
</script>

<template>
  <div class="flex flex-col gap-5">
    <form class="flex flex-wrap items-end gap-3 text-sm" @submit.prevent="search">
      <label>Login <input v-model="asked.actor" class="journalactor field mt-1 w-40" autocapitalize="none" spellcheck="false" /></label>
      <label>Project <input v-model="asked.project" class="journalproject field mt-1 w-40" autocapitalize="none" spellcheck="false" /></label>
      <button type="submit" class="journalsearch btn" :disabled="state.busy">Filter</button>
      <span class="ml-auto flex gap-2">
        <button type="button" class="verify btn" :disabled="state.busy" @click="verify">Check that nothing was altered</button>
        <a class="journalcsv btn" :href="csv" download>Export as CSV</a>
      </span>
    </form>
    <p v-if="state.why" class="text-sm text-warn" role="alert">{{ state.why }}</p>
    <div v-if="verdict" class="verdict rounded-md border bg-surface p-4 text-sm" :class="verdict.broken_at === null ? 'border-line' : 'border-warn text-warn'" role="status">
      <template v-if="verdict.broken_at === null"><strong>{{ count(verdict.entries, "entry", "entries") }}, each one follows from the one before.</strong> Note this fingerprint outside the server, to compare later: <code class="break-all">{{ verdict.last_hash }}</code></template>
      <strong v-else>Entry {{ verdict.broken_at }} does not follow from the one before: the journal was altered there.</strong>
    </div>
    <div v-if="loaded" class="overflow-x-auto rounded-md border border-line bg-surface">
      <table class="journal w-full text-left text-sm">
        <thead><tr class="border-b border-line text-xs text-ink-soft"><th v-for="h in ['When', 'Who', 'What', 'Project', 'On', 'Result']" :key="h" class="px-3 py-3 font-semibold">{{ h }}</th></tr></thead>
        <tbody>
          <tr v-for="r in rows" :key="r.seq" class="border-b border-line last:border-0">
            <td class="whitespace-nowrap px-3 py-2 text-ink-soft">{{ moment(r.at) }}</td>
            <td class="px-3 py-2 font-medium">{{ r.actor || "—" }}</td>
            <td class="px-3 py-2">{{ r.action }}</td>
            <td class="px-3 py-2">{{ r.project }}</td>
            <td class="break-all px-3 py-2">{{ r.target }}</td>
            <td class="px-3 py-2" :class="{ 'text-warn': result(r.outcome) !== 'Done' }">{{ result(r.outcome) }}</td>
          </tr>
          <tr v-if="!rows.length"><td colspan="6" class="px-3 py-3 text-ink-soft">No entry.</td></tr>
        </tbody>
      </table>
    </div>
    <button v-if="more" class="older btn self-start" :disabled="state.busy" @click="older">Older entries</button>
  </div>
</template>
