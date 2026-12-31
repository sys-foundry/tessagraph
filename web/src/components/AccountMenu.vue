<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { HttpError, sessionApi } from "../api";
import { message, session, welcome } from "../session";
import { openAdmin, pendingCount, store } from "../store";

const root = ref<HTMLElement | null>(null);
const open = ref(false);
const changing = ref(false);
const current = ref("");
const next = ref("");
const error = ref("");

const role = computed(() => store.projects.find((p) => p.id === store.projectId)?.role);
const initials = computed(() => {
  const words = (session.user?.name || session.user?.login || "?").split(/\s+/).filter(Boolean);
  const letters = words.length > 1 ? words.slice(0, 2).map((w) => [...w][0]).join("") : (words[0] ?? "").slice(0, 2);
  return letters.toUpperCase();
});

function close(): void {
  open.value = false;
  changing.value = false;
  current.value = next.value = error.value = "";
}

async function signOut(): Promise<void> {
  if (pendingCount.value > 0 && !window.confirm(`${pendingCount.value} edit(s) are not saved and will be lost. Sign out anyway?`)) return;
  try {
    await sessionApi.signOut();
  } catch (err) {
    // A session that ended already is what was asked for.
    if (!(err instanceof HttpError && err.status === 401)) {
      error.value = message(err);
      return;
    }
  }
  location.reload();
}

async function changePassword(): Promise<void> {
  error.value = "";
  try {
    const { user } = await sessionApi.changePassword(current.value, next.value);
    welcome(user);
    close();
    store.status = "Password changed. Your other sessions are closed";
  } catch (err) {
    error.value = message(err);
  }
}

function onClick(e: MouseEvent): void {
  if (root.value && !root.value.contains(e.target as Node)) close();
}
onMounted(() => document.addEventListener("click", onClick));
onUnmounted(() => document.removeEventListener("click", onClick));
</script>

<template>
  <div v-if="session.user" ref="root" class="relative" @keydown.escape="close">
    <button
      class="accountbtn flex h-7 w-7 items-center justify-center rounded-full bg-accent-soft text-[11px] font-semibold text-accent"
      :aria-label="'Account of ' + session.user.name"
      :aria-expanded="open"
      :title="session.user.name"
      @click="open ? close() : (open = true)"
    >{{ initials }}</button>
    <div v-if="open" class="accountmenu absolute right-0 top-9 z-30 w-64 whitespace-normal rounded border border-line bg-surface p-3 text-sm shadow-lg">
      <p class="font-semibold">{{ session.user.name }}</p>
      <p class="text-xs text-ink-soft">{{ session.user.login }}<template v-if="role"> · {{ role }} in this project</template></p>
      <form v-if="changing" class="mt-3 border-t border-line pt-3" @submit.prevent="changePassword">
        <label for="pw-current" class="block text-xs text-ink-soft">Current password</label>
        <input id="pw-current" v-model="current" type="password" autocomplete="current-password" required class="mt-1 h-8 w-full rounded border border-line bg-canvas px-2" />
        <label for="pw-next" class="mt-2 block text-xs text-ink-soft">New password, 12 characters or more</label>
        <input id="pw-next" v-model="next" type="password" autocomplete="new-password" minlength="12" required class="mt-1 h-8 w-full rounded border border-line bg-canvas px-2" />
        <button type="submit" class="mt-3 h-8 w-full rounded bg-accent text-xs text-white">Change password</button>
      </form>
      <div v-else class="mt-2 border-t border-line pt-1">
        <button v-if="!session.user.external" class="menulink w-full rounded text-left" @click="changing = true">Change password…</button>
        <button v-if="store.projects.length" class="mytokens menulink w-full rounded text-left" @click="close(); openAdmin('tokens')">Access tokens for scripts…</button>
        <button class="signout menulink w-full rounded text-left" @click="signOut">Sign out</button>
      </div>
      <p v-if="error" class="mt-2 text-xs text-warn" role="alert">{{ error }}</p>
    </div>
  </div>
</template>
