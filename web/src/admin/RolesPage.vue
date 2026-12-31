<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from "vue";
import { accountsApi, type AccountDto, type GrantDto, type Role } from "../api";
import { ROLES, loadProjects, store } from "../store";
import { session } from "../session";
import { attempts } from "./attempt";
import Icon from "../components/Icon.vue";

const MAY: Record<Role, string> = {
  reader: "Reader: reads and exports",
  author: "Author: also writes and comments",
  reviewer: "Reviewer: also approves and freezes versions",
  admin: "Administrator: also changes the settings and the roles",
};
const everywhere = computed(() => !!session.user?.server_admin);
const mine = computed(() => store.projects.filter((p) => everywhere.value || p.role === "admin"));
const project = ref(mine.value.some((p) => p.id === store.projectId) ? store.projectId : (mine.value[0]?.id ?? ""));
/** An administrator of the server may name a project that they cannot open. */
const other = ref("");
const people = ref<AccountDto[]>([]);
const grants = ref<GrantDto[]>([]);
const shown = ref("");
const { state, attempt } = attempts();

let reads = 0;
async function read(): Promise<void> {
  const asked = project.value;
  const mine = ++reads;
  let rows: GrantDto[];
  try {
    rows = asked ? await accountsApi.grants(asked) : [];
  } catch (err) {
    // The answer to an earlier question says nothing about this one.
    if (mine === reads) throw err;
    return;
  }
  if (mine !== reads) return;
  grants.value = rows;
  shown.value = asked;
}
watch(project, () => {
  shown.value = "";
  state.why = "";
  read().catch((err: unknown) => (state.why = String(err instanceof Error ? err.message : err)));
}, { immediate: true });
onMounted(async () => {
  if (everywhere.value) people.value = await accountsApi.users().catch(() => []);
});

const nameOf = (g: GrantDto): string => (g.kind === "group" ? g.subject : people.value.find((p) => p.login === g.subject)?.name || g.subject);

/** What the person may do changes at once, for themselves too. */
const give = (to: Omit<GrantDto, "role" | "project">, role: Role | null): Promise<boolean> => {
  const target = project.value;
  return attempt(async () => {
    try {
      await accountsApi.setRole({ project: target, kind: to.kind, subject: to.subject, role });
      await loadProjects();
    } finally {
      await read();
    }
  });
};

function takeBack(g: GrantDto): void {
  const last = g.kind === "user" && g.subject === session.user?.login ? " You may no longer be able to open it." : "";
  if (window.confirm(`Take back the role of ${nameOf(g)} in ${project.value}?${last}`)) void give(g, null);
}

const fresh = reactive({ kind: "user" as GrantDto["kind"], subject: "", role: "author" as Role });
async function add(): Promise<void> {
  const subject = fresh.subject;
  if ((await give({ kind: fresh.kind, subject: subject.trim() }, fresh.role)) && fresh.subject === subject) fresh.subject = "";
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <div class="flex flex-wrap items-end gap-3 text-sm">
      <label v-if="mine.length">Project <select v-model="project" class="roleproject field mt-1 w-64">
        <option v-for="p in mine" :key="p.id" :value="p.id">{{ p.name }}</option>
        <option v-if="project && !mine.some((p) => p.id === project)" :value="project">{{ project }}</option>
      </select></label>
      <form v-if="everywhere" class="flex items-end gap-2" @submit.prevent="project = other.trim() || project">
        <label>{{ mine.length ? "Or another one, by" : "Project, by" }} the name of its folder <input v-model="other" class="otherproject field mt-1 w-56" autocapitalize="none" spellcheck="false" /></label>
        <button type="submit" class="showproject btn">Show</button>
      </form>
    </div>
    <p v-if="state.why" class="text-sm text-warn" role="alert">{{ state.why }}</p>
    <template v-if="shown">
      <div class="overflow-x-auto rounded-md border border-line bg-surface">
        <table class="roletable w-full text-left text-sm">
          <thead><tr class="border-b border-line text-xs text-ink-soft"><th class="px-4 py-3 font-semibold">Who</th><th class="px-4 py-3 font-semibold">May</th><th /></tr></thead>
          <tbody>
            <tr v-for="g in grants" :key="g.kind + g.subject" class="border-b border-line last:border-0" :data-subject="g.subject">
              <td class="px-4 py-2"><strong>{{ nameOf(g) }}</strong> <span class="text-ink-soft">{{ g.kind === "group" ? "group" : g.subject }}</span></td>
              <td class="px-4 py-2"><select class="grantrole field h-8 w-auto" :aria-label="'Role of ' + nameOf(g)" :value="g.role" :disabled="state.busy" @change="give(g, ($event.target as HTMLSelectElement).value as Role)"><option v-for="r in ROLES" :key="r" :value="r">{{ MAY[r] }}</option></select></td>
              <td class="px-4 py-2 text-right"><button class="takeback subbtn text-warn" :disabled="state.busy" @click="takeBack(g)">Take back</button></td>
            </tr>
            <tr v-if="!grants.length"><td colspan="3" class="px-4 py-3 text-ink-soft">Nobody has a role in “{{ shown }}” yet.</td></tr>
          </tbody>
        </table>
      </div>
      <form class="flex flex-wrap items-end gap-2 text-sm" @submit.prevent="add">
        <label>Give a role to <select v-model="fresh.kind" class="grantkind field mt-1 w-32"><option value="user">A person</option><option value="group">A group</option></select></label>
        <label>{{ fresh.kind === "user" ? "Login" : "Group of your organisation" }} <input v-model="fresh.subject" class="grantsubject field mt-1 w-48" autocomplete="off" autocapitalize="none" spellcheck="false" required :list="fresh.kind === 'user' ? 'logins' : undefined" /></label>
        <datalist id="logins"><option v-for="p in people" :key="p.login" :value="p.login">{{ p.name }}</option></datalist>
        <label>Role <select v-model="fresh.role" class="newrole field mt-1 w-80"><option v-for="r in ROLES" :key="r" :value="r">{{ MAY[r] }}</option></select></label>
        <button type="submit" class="addrole btn" :disabled="state.busy"><Icon name="plus" :size="16" /> Give</button>
      </form>
      <p class="text-sm text-ink-soft">With several roles, the highest counts.</p>
    </template>
  </div>
</template>
