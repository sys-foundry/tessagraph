<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { sessionApi, type PersonDto } from "../api";
import { checkAgain, message, session, welcome } from "../session";
import { pendingCount } from "../store";

const emit = defineEmits<{ ready: [] }>();

const login = ref(session.user?.login ?? "");
const password = ref("");
const again = ref("");
const busy = ref(false);
const invited = computed(() => session.invitation !== "");
const MIN_LENGTH = 12;

function done(user: PersonDto): void {
  password.value = "";
  again.value = "";
  // Another person would start the page again, and lose what is not saved.
  const owner = session.user?.login;
  if (session.expired && user.login !== owner && pendingCount.value > 0) {
    login.value = owner ?? "";
    session.error = `${user.login} is signed in here now. Sign in as ${owner} to keep what is not saved, or reload the page to drop it.`;
    return;
  }
  const next = welcome(user);
  if (next === "load") emit("ready");
  if (next === "restart") location.reload();
}

async function submit(): Promise<void> {
  if (invited.value && password.value !== again.value) {
    session.error = "The two passwords differ";
    return;
  }
  busy.value = true;
  session.error = "";
  try {
    const { user } = invited.value
      ? await sessionApi.accept(session.invitation, password.value)
      : await sessionApi.signIn(login.value, password.value);
    done(user);
  } catch (err) {
    session.error = message(err);
  } finally {
    busy.value = false;
  }
}

/** The page of the provider opens in a new tab when this one holds edits. */
async function onFocus(): Promise<void> {
  if (!session.expired || busy.value) return;
  const user = await checkAgain().catch(() => null);
  if (!user || !session.expired) return;
  done(user);
}
const root = ref<HTMLElement | null>(null);
onMounted(() => {
  window.addEventListener("focus", onFocus);
  // The keyboard may still be in the document behind.
  root.value?.querySelector<HTMLElement>("a, input")?.focus();
});
onUnmounted(() => window.removeEventListener("focus", onFocus));
</script>

<template>
  <div ref="root" class="signin fixed inset-0 z-[60] flex items-center justify-center bg-canvas/95 p-4" role="dialog" aria-modal="true" aria-labelledby="signin-title">
    <form class="w-full max-w-sm rounded-lg border border-line bg-surface p-6 shadow-lg" @submit.prevent="submit">
      <h1 id="signin-title" class="text-lg font-semibold tracking-tight">
        {{ invited ? "Choose your password" : session.expired ? "Your session has ended" : "Sign in to Tessagraph" }}
      </h1>
      <p v-if="invited" class="mt-1 text-sm text-ink-soft">At least {{ MIN_LENGTH }} characters. A short sentence is easy to remember and hard to guess.</p>
      <p v-else-if="session.expired" class="mt-1 text-sm text-ink-soft">
        Sign in again to go on.<template v-if="pendingCount > 0"> What you have not saved yet is kept.</template>
      </p>

      <a
        v-if="session.provider && !invited"
        class="signin-provider mt-5 flex h-10 w-full items-center justify-center rounded bg-accent text-sm font-medium text-white"
        href="/api/auth/oidc/start"
        :target="session.expired ? '_blank' : undefined"
      >Continue with your organisation account</a>
      <p v-if="session.provider && !invited" class="mt-5 border-t border-line pt-4 text-xs text-ink-soft">Or with a local account:</p>

      <template v-if="!invited">
        <label for="signin-login" class="mt-3 block text-sm">Login</label>
        <input id="signin-login" v-model="login" class="signin-field" autocomplete="username" autocapitalize="none" spellcheck="false" required />
      </template>
      <label for="signin-password" class="mt-3 block text-sm">Password</label>
      <input id="signin-password" v-model="password" class="signin-field" type="password" :autocomplete="invited ? 'new-password' : 'current-password'" :minlength="invited ? MIN_LENGTH : undefined" required />
      <template v-if="invited">
        <label for="signin-again" class="mt-3 block text-sm">Same password again</label>
        <input id="signin-again" v-model="again" class="signin-field" type="password" autocomplete="new-password" required />
      </template>

      <p v-if="session.error" class="signin-error mt-3 text-sm text-warn" role="alert">{{ session.error }}</p>
      <button
        type="submit"
        class="signin-submit mt-5 h-10 w-full rounded text-sm font-medium disabled:opacity-50"
        :class="session.provider && !invited ? 'border border-line' : 'bg-accent text-white'"
        :disabled="busy"
      >{{ invited ? "Save and sign in" : "Sign in" }}</button>
    </form>
  </div>
</template>

<style scoped>
@reference "../style.css";
.signin-field {
  @apply mt-1 h-10 w-full rounded border border-line bg-canvas px-3 text-sm outline-none focus:border-accent;
}
</style>
