<script setup lang="ts">
import { onMounted, reactive, ref } from "vue";
import { accountsApi, type AccountDto } from "../api";
import { session } from "../session";
import { attempts, once } from "./attempt";
import Icon from "../components/Icon.vue";
import Secret from "./Secret.vue";

const people = ref<AccountDto[]>([]);
const loaded = ref(false);
const open = ref("");
const { state, attempt } = attempts();

const read = async (): Promise<void> => {
  people.value = await accountsApi.users();
  loaded.value = true;
};
onMounted(() => attempt(read));

const link = (secret: string): string => `${location.origin}/#invite=${secret}`;
const stateOf = (p: AccountDto): string => (!p.active ? "Blocked" : p.invited ? "Has not signed in yet" : p.external ? "Organisation account" : "Active");
const myself = (p: AccountDto): boolean => p.login === session.user?.login;

const person = reactive({ login: "", name: "", server_admin: false });
const add = (): Promise<boolean> =>
  attempt(async () => {
    const sent = { ...person };
    once.invitation = await accountsApi.addUser({ ...sent, login: sent.login.trim(), name: sent.name.trim() });
    // Someone else may be typed in already.
    if (person.login === sent.login) Object.assign(person, { login: "", name: "", server_admin: false });
    await read();
  });

const invite = (p: AccountDto): Promise<boolean> =>
  attempt(async () => {
    once.invitation = await accountsApi.invite(p.login);
    await read();
  });

function change(p: AccountDto, to: { active?: boolean; server_admin?: boolean }): void {
  if (to.active === false && !window.confirm(`Block ${p.name || p.login}? Their sessions end now, and what they wrote stays.`)) return;
  void attempt(async () => {
    await accountsApi.changeUser(p.login, to);
    await read();
  });
}

function endSessions(p: AccountDto): void {
  if (window.confirm(`Sign ${p.name || p.login} out everywhere?`)) void attempt(async () => void (await accountsApi.endSessions(p.login)));
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <Secret v-if="once.invitation" :key="once.invitation.invitation" :label="`Link for ${once.invitation.login}.`" :value="link(once.invitation.invitation)" @close="once.invitation = null">Send it to them: they choose their password there. It works once, for 72 hours, and is not shown again.</Secret>
    <p v-if="state.why" class="text-sm text-warn" role="alert">{{ state.why }}</p>
    <div v-if="loaded" class="divide-y divide-line rounded-md border border-line bg-surface">
      <section v-for="p in people" :key="p.login" class="personrow" :data-login="p.login">
        <button class="flex w-full items-center gap-3 px-4 py-3 text-left hover:bg-canvas" :aria-expanded="open === p.login" @click="open = open === p.login ? '' : p.login">
          <Icon :name="open === p.login ? 'down' : 'right'" :size="16" />
          <strong class="min-w-0 flex-1 truncate">{{ p.name || p.login }} <span class="font-normal text-ink-soft">{{ p.login }}</span></strong>
          <span v-if="p.server_admin" class="text-sm text-ink-soft max-sm:hidden">Administrator of the server</span>
          <span class="personstate w-44 text-right text-sm" :class="p.active ? 'text-ink-soft' : 'text-warn'">{{ stateOf(p) }}</span>
        </button>
        <div v-if="open === p.login" class="flex flex-wrap gap-2 bg-canvas px-4 py-4 sm:pl-11">
          <button v-if="!p.external && p.active" class="invite btn" :disabled="state.busy" @click="invite(p)">{{ p.invited ? "New link" : "Link for a new password" }}</button>
          <button class="makeadmin btn" :disabled="state.busy || myself(p)" @click="change(p, { server_admin: !p.server_admin })">{{ p.server_admin ? "No longer an administrator" : "Make administrator of the server" }}</button>
          <button v-if="p.active" class="endsessions btn" :disabled="state.busy" @click="endSessions(p)">Sign out everywhere</button>
          <button class="block btn" :class="{ 'text-warn': p.active }" :disabled="state.busy || myself(p)" @click="change(p, { active: !p.active })">{{ p.active ? "Block" : "Let in again" }}</button>
          <p v-if="myself(p)" class="w-full text-sm text-ink-soft">This is you: another administrator can block you or take this right back.</p>
        </div>
      </section>
    </div>
    <form class="flex flex-wrap items-end gap-3 text-sm" @submit.prevent="add">
      <label>Name <input v-model="person.name" class="personname field mt-1 w-56" autocomplete="off" placeholder="Anna Ames" /></label>
      <label>Login <input v-model="person.login" class="personlogin field mt-1 w-44" autocomplete="off" autocapitalize="none" spellcheck="false" required placeholder="anna" /></label>
      <label class="flex h-9 items-center gap-2"><input v-model="person.server_admin" type="checkbox" class="personadmin h-4 w-4 accent-accent" /> Administers the server</label>
      <button type="submit" class="addperson btn" :disabled="state.busy"><Icon name="plus" :size="16" /> Invite</button>
    </form>
    <p class="text-sm text-ink-soft">An account opens no project by itself: give a role in “Roles”.<template v-if="session.provider"> People of your organisation appear here after they sign in for the first time.</template></p>
  </div>
</template>
