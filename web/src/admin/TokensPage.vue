<script setup lang="ts">
import { computed, onMounted, reactive, ref } from "vue";
import { accountsApi, type Role, type TokenDto } from "../api";
import { session } from "../session";
import { ROLES, store } from "../store";
import { humanise } from "../labels";
import { attempts, day, once } from "./attempt";
import Icon from "../components/Icon.vue";
import Secret from "./Secret.vue";

const tokens = ref<TokenDto[]>([]);
const loaded = ref(false);
const { state, attempt } = attempts();
const read = async (): Promise<void> => {
  tokens.value = await accountsApi.tokens();
  loaded.value = true;
};
onMounted(() => attempt(read));

const fresh = reactive({ name: "", project: store.projectId || (store.projects[0]?.id ?? ""), role: "reader" as Role, days: 90 });
/** Never more than what the person may do there. */
const allowed = computed(() => {
  const mine = store.projects.find((p) => p.id === fresh.project)?.role ?? "reader";
  return ROLES.slice(0, ROLES.indexOf(mine) + 1);
});
const add = (): Promise<boolean> =>
  attempt(async () => {
    const role = allowed.value.includes(fresh.role) ? fresh.role : "reader";
    const name = fresh.name;
    once.token = (await accountsApi.addToken({ name: name.trim(), project: fresh.project, role, days: fresh.days })).token;
    if (fresh.name === name) fresh.name = "";
    await read();
  });
function revoke(t: TokenDto): void {
  if (!window.confirm(`Delete the token “${t.name}”? The scripts that use it stop working.`)) return;
  void attempt(async () => {
    await accountsApi.revokeToken(t.id);
    await read();
  });
}
const projectName = (id: string): string => store.projects.find((p) => p.id === id)?.name ?? id;
</script>

<template>
  <div class="flex flex-col gap-6">
    <Secret v-if="once.token" :key="once.token" label="Your new token." :value="once.token" @close="once.token = ''">Copy it now: it is not shown again. Whoever holds it can do the same as the script.</Secret>
    <p v-if="state.why" class="text-sm text-warn" role="alert">{{ state.why }}</p>
    <ul v-if="loaded" class="divide-y divide-line rounded-md border border-line bg-surface text-sm">
      <li v-for="t in tokens" :key="t.id" class="tokenrow flex items-center gap-3 px-4 py-3">
        <strong>{{ t.name }}</strong>
        <span class="text-ink-soft">{{ humanise(t.role) }} in {{ projectName(t.project) }}, until {{ day(t.expires_at) }}</span>
        <button class="revoke subbtn ml-auto text-warn" :disabled="state.busy" @click="revoke(t)">Delete…</button>
      </li>
      <li v-if="!tokens.length" class="px-4 py-3 text-ink-soft">No token yet.</li>
    </ul>
    <form class="flex flex-wrap items-end gap-3 text-sm" @submit.prevent="add">
      <label>What it is for <input v-model="fresh.name" class="tokenname field mt-1 w-48" required placeholder="Nightly export" /></label>
      <label>Project <select v-model="fresh.project" class="tokenproject field mt-1 w-48"><option v-for="p in store.projects" :key="p.id" :value="p.id">{{ p.name }}</option></select></label>
      <label>Role <select v-model="fresh.role" class="tokenrole field mt-1 w-36"><option v-for="r in allowed" :key="r" :value="r">{{ humanise(r) }}</option></select></label>
      <label>Days <input v-model.number="fresh.days" type="number" min="1" max="366" required class="tokendays field mt-1 w-24" /></label>
      <button type="submit" class="addtoken btn" :disabled="state.busy"><Icon name="plus" :size="16" /> Create</button>
    </form>
    <p v-if="session.provider" class="groupnote text-sm text-ink-soft">With a role that you have through a group of your organisation, a token works for 7 days after your last sign-in. For a script that runs without you, ask for a role given to you directly.</p>
  </div>
</template>
