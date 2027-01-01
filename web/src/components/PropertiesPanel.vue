<script setup lang="ts">
import { watch, reactive, computed, ref, type Ref } from "vue";
import Icon from "./Icon.vue";
import TypeIcon from "./TypeIcon.vue";
import { humanise, relLabel, kindLabel } from "../labels";
import { can, goToItem, store, uidOf, selectedItem, pastState, editField, removeLink, pushLinks, decide, acceptLink } from "../store";
import { api, type ApprovalDto, type HistoryDto, type CommentsDto, type ItemFullDto, type LinkDto, type LinkStateDto, type SearchHit } from "../api";

/** Right panel with tabs — v0.1.5: Properties / Review / History,
 * actually fed (outgoing links, comments, history). */
const tab = ref<"props" | "review" | "hist">("props");

const form = reactive({ title: "", status: "", context: "", owner: "", section: "" });

const fields = ["title", "status", "context", "owner", "section"] as const;

// The form follows the item: another selection, another project, or a value
// changed in another view or by a save.
watch(
  () => [store.projectId, ...fields.map((f) => selectedItem.value?.[f] ?? "")],
  () => {
    for (const f of fields) form[f] = selectedItem.value?.[f] ?? "";
  },
  { immediate: true },
);

function edit(field: keyof typeof form): void {
  const it = selectedItem.value;
  if (it && !frozen.value) editField(it.id, field, form[field]);
}

/** Nothing to edit: a table row, or the past state that the document shows. */
const frozen = computed(() => !!selectedItem.value?.readonly || pastState.value || !can("author"));

/** Last question asked for each list. */
const asked = new WeakMap<object, number>();

/** Loads something about the selected item. The answer is dropped if the
 * selection, or the project, has changed in the meantime, or if it was asked
 * again since. */
async function forSelection<T>(target: Ref<T | null>, load: (id: string) => Promise<T>): Promise<void> {
  const id = store.selectedId;
  const project = store.projectId;
  const run = (asked.get(target) ?? 0) + 1;
  asked.set(target, run);
  target.value = null;
  if (!selectedItem.value || !id) return;
  const answer = await load(id).catch(() => null);
  if (run === asked.get(target) && id === store.selectedId && project === store.projectId) target.value = answer;
}

// ---- Review: decisions + comments ---------------------------------------
const comments = ref<CommentsDto | null>(null);
/** What is being written, for each item: a comment never moves to another. */
const drafts = reactive<Record<string, string>>({});
const draftKey = computed(() => `${store.projectId}\n${store.selectedId ?? ""}`);
const newComment = computed({
  get: () => drafts[draftKey.value] ?? "",
  set: (text: string) => {
    drafts[draftKey.value] = text;
  },
});

const loadComments = (): Promise<void> => forSelection(comments, api.comments);

const busy = ref(false);

/** One request at a time: a second click waits for the answer to the first. */
async function once(run: () => Promise<boolean>, reload: () => Promise<void>): Promise<void> {
  if (busy.value) return;
  busy.value = true;
  try {
    await run();
    // After a refusal too: what is on screen may be out of date.
    await reload();
  } finally {
    busy.value = false;
  }
}

const canDecide = computed(() => !pastState.value && can("reviewer"));

function decideOn(meaning: "reviewed" | "approved" | "rejected"): void {
  const it = selectedItem.value;
  if (it && canDecide.value) void once(() => decide(it, meaning), loadComments);
}

const when = (a: ApprovalDto): string => {
  const at = new Date(Number(a.at));
  return Number.isNaN(at.getTime()) ? a.at : at.toLocaleString();
};

// ---- Links: what each one is worth ---------------------------------------
const linkStates = ref<{ rows: LinkStateDto[] } | null>(null);

const loadLinkStates = (): Promise<void> => forSelection(linkStates, api.linkStates);

const LINK_NOTES: Partial<Record<LinkStateDto["state"], string>> = {
  changed: "The target has changed since",
  unrecorded: "Never checked",
  missing: "The target does not exist",
  obsolete: "The target is obsolete",
};

const stateOf = (l: LinkDto): LinkStateDto | undefined =>
  linkStates.value?.rows.find((s) => s.rel === l.rel && s.to === l.to);

function noteOf(l: LinkDto): string {
  const s = stateOf(l);
  const note = s && LINK_NOTES[s.state];
  return note ? `${note}${s.state === "changed" ? ` revision ${s.accepted_revision}` : ""}` : "";
}

const canAccept = (l: LinkDto): boolean =>
  !frozen.value && ["changed", "unrecorded"].includes(stateOf(l)?.state ?? "");

/** The target of a link to check, as it was read: an acceptance is about this
 * text, whatever the target becomes in the meantime. */
const target = ref<ItemFullDto | null>(null);

function readTarget(l: LinkDto): void {
  void forSelection(target, () =>
    api.item(l.to).catch((err: unknown) => {
      store.status = `Cannot read ${l.to}: ${err instanceof Error ? err.message : String(err)}`;
      return null as never;
    }),
  );
}

const readOf = (l: LinkDto): ItemFullDto | null => (canAccept(l) && target.value?.id === l.to ? target.value : null);

function accept(l: LinkDto): void {
  const it = selectedItem.value;
  const read = readOf(l);
  if (!it || !read) return;
  void once(
    () => acceptLink(it, l, read),
    () => {
      // Accepted, or refused because it has changed: to be read again.
      target.value = null;
      return loadLinkStates();
    },
  );
}

async function sendComment(): Promise<void> {
  const it = selectedItem.value;
  const draft = newComment.value;
  const body = draft.trim();
  const key = draftKey.value;
  if (!it || !body || !can("author")) return;
  try {
    await api.addComment({ item: it.id, actor: "local", body });
    // What was written since it was sent stays.
    if (drafts[key] === draft) delete drafts[key];
    store.status = "Comment added";
    await loadComments();
  } catch (err) {
    store.status = `Comment rejected: ${err instanceof Error ? err.message : String(err)}`;
  }
}

// ---- History ------------------------------------------------------------
const history = ref<HistoryDto | null>(null);

const loadHistory = (): Promise<void> => forSelection(history, api.history);

watch(
  () => [store.projectId, store.selectedId, selectedItem.value?.revision, tab.value],
  () => {
    target.value = null;
    if (tab.value === "props") void loadLinkStates();
    if (tab.value === "review") void loadComments();
    if (tab.value === "hist") void loadHistory();
  },
  { immediate: true },
);

const links = computed(() => selectedItem.value?.links ?? []);
/** Titles of the linked items that no open document holds. */
const titles = reactive<Record<string, string>>({});
/** Titles asked for, whatever the answer: once for each selection. */
const askedTitles = new Set<string>();
watch(() => [store.projectId, store.selectedId], () => askedTitles.clear());
/** Title of a linked item, or its number when it is not in the project. */
const titleOf = (id: string): string => store.items.find((i) => i.id === id)?.title ?? titles[`${store.projectId}\n${id}`] ?? id;
watch(
  () => links.value.map((l) => l.to).filter((id) => titleOf(id) === id),
  (ids) => {
    const project = store.projectId;
    for (const id of ids) {
      const key = `${project}\n${id}`;
      if (askedTitles.has(key)) continue;
      askedTitles.add(key);
      void api.item(id).then((i) => (titles[key] = i.title), () => undefined);
    }
  },
  { immediate: true },
);
const attrs = computed(() => Object.entries(selectedItem.value?.attrs ?? {}));
/** v0.1.20 — creation / edit of outgoing links (traceability):
 * rel from the typed vocabulary (store.linkRels), target picked among
 * the items that match what is typed (datalist). Same PENDING queue as the other edits. */
const relations = computed(() => [...new Set(store.linkRels.map((r) => r.rel))]);
const newRel = ref(store.linkRels[0]?.rel ?? "derived_from");
const newTo = ref("");
const editing = ref("");
const editRel = ref("");
const editTo = ref("");

/** Items proposed for the target being typed. */
const targets = ref<SearchHit[]>([]);
let targetsRun = 0;
watch([newTo, editTo], async (now, former) => {
  const typed = (now[0] === former[0] ? now[1] : now[0]).trim();
  const run = ++targetsRun;
  const project = store.projectId;
  const rows = typed ? await api.suggest(typed).then((r) => r.rows ?? [], () => []) : [];
  if (run === targetsRun && project === store.projectId) targets.value = rows;
});

// What is typed and proposed belongs to the project.
watch(
  () => store.projectId,
  () => {
    newTo.value = "";
    targets.value = [];
    targetsRun++;
  },
);

// An open link edit belongs to the item it was opened on.
watch(
  () => [store.projectId, store.selectedId, frozen.value],
  () => {
    editing.value = "";
  },
);

function addLink(): void {
  const item = selectedItem.value;
  const to = newTo.value.trim();
  if (frozen.value) return;
  if (!item || !to) {
    store.status = "Link: enter the target id";
    return;
  }
  pushLinks(item.id, newRel.value, to);
  newTo.value = "";
}

function startEditLink(rel: string, to: string): void {
  editing.value = rel + "|" + to;
  editRel.value = rel;
  editTo.value = to;
}

function applyEditLink(id: string, oldRel: string, oldTo: string): void {
  const to = editTo.value.trim();
  const rel = editRel.value;
  editing.value = "";
  if (frozen.value || !to || (rel === oldRel && to === oldTo)) return;
  removeLink(id, oldRel, oldTo);
  pushLinks(id, rel, to);
}
</script>

<template>
  <aside class="flex w-72 shrink-0 flex-col border-l border-line bg-surface text-sm">
    <div class="flex shrink-0 border-b border-line text-sm">
      <button class="rtab flex-1 py-2" :class="{ 'border-b-2 border-accent font-semibold text-accent': tab === 'props' }" @click="tab = 'props'">Properties</button>
      <button class="rtab flex-1 py-2" :class="{ 'border-b-2 border-accent font-semibold text-accent': tab === 'review' }" @click="tab = 'review'">Review</button>
      <button class="rtab flex-1 py-2" :class="{ 'border-b-2 border-accent font-semibold text-accent': tab === 'hist' }" @click="tab = 'hist'">History</button>
    </div>

    <div class="min-h-0 flex-1 overflow-auto px-4 py-4 text-sm">
      <template v-if="selectedItem">
        <!-- Properties -->
        <template v-if="tab === 'props'">
          <p class="flex items-center gap-1 text-xs text-ink-soft"><TypeIcon :kind="selectedItem.kind" :size="15" /> {{ kindLabel(selectedItem.kind) }} {{ uidOf(selectedItem.id) }}</p>
          <h2 class="flex items-center gap-2 text-base font-semibold">
            {{ selectedItem.title }}
            <span v-if="selectedItem.readonly" class="rounded bg-warn/10 px-1.5 py-0.5 text-[10px] text-warn">Read-only</span>
          </h2>
          <label for="prop-title" class="mt-2 block text-ink-soft">Title</label>
          <input id="prop-title" class="propin mt-0.5" :readonly="frozen" v-model="form.title" @input="edit('title')" />
          <label for="prop-status" class="mt-2 block text-ink-soft">Status</label>
          <select id="prop-status" class="propin mt-0.5" :disabled="frozen" v-model="form.status" @change="edit('status')">
            <option v-for="s in store.boot?.statuses ?? []" :key="s" :value="s">{{ humanise(s) }}</option>
          </select>
          <label for="prop-context" class="mt-2 block text-ink-soft">Context</label>
          <input id="prop-context" class="propin mt-0.5" :readonly="frozen" v-model="form.context" @input="edit('context')" />
          <label for="prop-owner" class="mt-2 block text-ink-soft">Owner</label>
          <input id="prop-owner" class="propin mt-0.5" :readonly="frozen" v-model="form.owner" @input="edit('owner')" />
          <label for="prop-section" class="mt-2 block text-ink-soft">Section</label>
          <input id="prop-section" class="propin mt-0.5" :readonly="frozen" v-model="form.section" @input="edit('section')" />
          <h3 class="mt-3 text-sm font-semibold">Attributes</h3>
          <p v-for="[k, v] in attrs" :key="k" class="mt-0.5 break-all text-ink-soft"><b class="font-medium text-ink">{{ humanise(k) }}</b> {{ v }}</p>
          <h3 class="mt-3 text-sm font-semibold">Links</h3>
          <div v-for="l in links" :key="l.rel + l.to" class="mt-0.5 flex flex-wrap items-center gap-1">
            <template v-if="!frozen && editing === l.rel + '|' + l.to">
              <select v-model="editRel" class="linkeditrel h-8 min-w-0 rounded border border-line bg-surface text-xs" :aria-label="'Edited relation of ' + selectedItem.id">
                <option v-for="r in relations" :key="r" :value="r">{{ relLabel(r) }}</option>
              </select>
              <input v-model="editTo" list="tessagraph-item-ids" class="linkeditto h-8 min-w-0 flex-1 rounded border border-line bg-surface px-1 text-xs" :aria-label="'New target (was: ' + l.to + ')'" @keydown.enter="applyEditLink(selectedItem!.id, l.rel, l.to)" @keydown.escape="editing = ''" />
              <button class="flex h-5 w-5 items-center justify-center rounded text-accent hover:bg-accent-soft" title="Apply edited link" aria-label="Apply edited link" @click="applyEditLink(selectedItem!.id, l.rel, l.to)"><Icon name="check" :size="14" /></button>
            </template>
            <template v-else>
              <button class="linkgo flex-1 truncate rounded px-1 text-left text-accent hover:bg-accent-soft" :title="'Open ' + l.to" @click="goToItem(l.to)"><span class="block text-xs text-ink-soft">{{ relLabel(l.rel) }}</span>{{ titleOf(l.to) }}</button>
              <button v-if="!frozen" class="flex h-5 w-5 items-center justify-center rounded text-ink-soft hover:bg-accent-soft" :title="'Edit ' + l.rel + ' → ' + l.to" :aria-label="'Edit ' + l.rel + ' → ' + l.to" @click="startEditLink(l.rel, l.to)"><Icon name="edit" :size="14" /></button>
              <button v-if="!frozen" class="flex h-5 w-5 items-center justify-center rounded text-ink-soft hover:bg-accent-soft" :title="'Remove ' + l.rel" :aria-label="'Remove ' + l.rel" @click="removeLink(selectedItem!.id, l.rel, l.to)"><Icon name="close" :size="14" /></button>
              <p v-if="noteOf(l)" class="linknote flex w-full items-center gap-1 pl-1 text-warn">
                <span class="flex-1">{{ noteOf(l) }}</span>
                <button v-if="readOf(l)" class="linkaccept subbtn" :disabled="busy" :title="'I have read ' + l.to + ' again: the link still holds'" @click="accept(l)">Accept</button>
                <button v-else-if="canAccept(l)" class="linkread subbtn" :title="'Show what ' + l.to + ' says now'" @click="readTarget(l)">Read</button>
              </p>
              <div v-if="readOf(l)" class="linktarget w-full rounded border border-line bg-canvas px-2 py-1">
                <b>{{ target?.title }}</b>
                <p class="max-h-60 overflow-auto whitespace-pre-wrap break-words">{{ target?.body_md }}</p>
                <p v-for="(v, k) in target?.attrs" class="break-all text-ink-soft" :key="k">{{ humanise(String(k)) }}: {{ v }}</p>
              </div>
            </template>
          </div>
          <p v-if="links.length === 0" class="text-ink-soft">No link yet.</p>
          <div v-if="!frozen" class="mt-1 flex items-center gap-1">
            <select v-model="newRel" class="linknewrel h-8 min-w-0 rounded border border-line bg-surface text-xs" aria-label="New link relation">
              <option v-for="r in relations" :key="r" :value="r">{{ relLabel(r) }}</option>
            </select>
            <input v-model="newTo" list="tessagraph-item-ids" placeholder="Number" class="linknewto h-8 min-w-0 flex-1 rounded border border-line bg-surface px-1 text-xs" aria-label="New link target" @keydown.enter="addLink" />
            <button class="subbtn text-accent" data-testid="link-add" title="Add the link" @click="addLink">+ Link</button>
          </div>
          <datalist id="tessagraph-item-ids">
            <option v-for="t in targets" :key="t.id" :value="t.id">{{ t.title }}</option>
          </datalist>
          <div v-if="!frozen && store.split.open" class="mt-2">
            <button class="subbtn text-accent" @click="store.split.selectedId && pushLinks(selectedItem!.id, store.linkRels[0]?.rel ?? 'derived_from', store.split.selectedId)">+ Link to the item selected on the right</button>
          </div>
        </template>

        <!-- Review -->
        <template v-else-if="tab === 'review'">
          <h2 class="text-sm font-semibold">{{ selectedItem.id }}</h2>
          <div class="mt-2 flex gap-1">
            <button class="dec-relu subbtn flex-1" :disabled="!canDecide || busy" @click="decideOn('reviewed')">Reviewed</button>
            <button class="dec-approve subbtn flex-1 text-accent" :disabled="!canDecide || busy" @click="decideOn('approved')">Approve</button>
            <button class="dec-refuse subbtn flex-1 text-warn" :disabled="!canDecide || busy" @click="decideOn('rejected')">Reject</button>
          </div>
          <h3 class="mt-3 text-sm font-semibold">Decisions</h3>
          <p v-for="a in comments?.approvals ?? []" :key="a.actor + a.meaning + a.revision" class="decision mt-1" :class="{ 'text-ink-soft': a.revision !== selectedItem.revision }">
            <b>{{ humanise(a.meaning) }}</b> by {{ a.actor }} on revision {{ a.revision }}<template v-if="a.revision !== selectedItem.revision"> (now {{ selectedItem.revision }})</template>
            <span class="block text-ink-soft">{{ when(a) }}</span>
          </p>
          <p v-if="(comments?.approvals ?? []).length === 0" class="text-ink-soft">No decision yet.</p>
          <h3 class="mt-3 text-sm font-semibold">Comments</h3>
          <div v-for="t in comments?.threads ?? []" :key="String(t.uid ?? t.body)" class="cmt mt-1 rounded border border-line bg-canvas px-2 py-1">
            <span class="font-medium">{{ t.author ?? "?" }}</span>
            <span class="ml-1 text-ink-soft">{{ t.body }}</span>
          </div>
          <p v-if="(comments?.threads ?? []).length === 0" class="text-ink-soft">No comment yet.</p>
          <template v-if="can('author')">
            <textarea v-model="newComment" aria-label="New comment" class="newcmt mt-2 min-h-[2.4rem] w-full rounded border border-line bg-canvas px-2 py-1 outline-none focus:border-accent" placeholder="New comment…" />
            <button class="cmtsubmit mt-1 w-full rounded bg-accent px-2 py-1 text-white" @click="sendComment">Post</button>
          </template>
        </template>

        <!-- History -->
        <template v-else>
          <h2 class="text-sm font-semibold">{{ selectedItem.id }}</h2>
          <div v-for="(r, k) in history?.revisions ?? []" :key="k" class="histrow mt-1 rounded border border-line bg-canvas px-2 py-1">
            <span class="font-medium">r{{ r.revision ?? k }}</span>
            <span v-if="r.actor" class="ml-1">{{ r.actor }}</span>
            <span v-if="r.at" class="ml-1 text-ink-soft">{{ r.at }}</span>
          </div>
          <p v-if="(history?.revisions ?? []).length === 0" class="hist-empty mt-1 text-ink-soft">No change recorded yet.</p>
        </template>
      </template>

      <p v-else class="text-ink-soft">Click on an item of the document to see its details here.</p>
    </div>
  </aside>
</template>
