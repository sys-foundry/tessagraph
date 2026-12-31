<script setup lang="ts">
import { computed, nextTick, onUnmounted, reactive, ref, watch, type ObjectDirective } from "vue";
import { can, docSynthetic, exitCompare, pushSectionRename, refreshDoc, store, uidOf, type CmpInfo } from "../store";
import { api, type ItemDto, type CompareChanged } from "../api";
import ItemCard from "../components/ItemCard.vue";

type CardItem = ItemDto & { body_md?: string };

const props = defineProps<{ side?: "main" | "second" | undefined }>();

const isSecond = computed(() => props.side === "second");
const doc = computed(() => (isSecond.value ? store.split.doc : store.doc));
const docId = computed(() => (isSecond.value ? store.split.docId : store.docId));

const sections = computed(() => doc.value?.sections ?? []);

/** Cards by section, each with its statement from the shared cache. */
const grouped = computed(() =>
  sections.value.map((s) => ({
    name: s.name,
    items: s.items.map((i): CardItem => ({ ...i, body_md: store.bodies[i.id] ?? "" })),
  })),
);

// ---- Large documents -------------------------------------------------
// A card holds an editor, and hundreds of them take a second to build. Only
// the cards near the screen are built; the others are plain text, which the
// search of the browser still finds, and become cards when they come near.
/** Distance from the screen, in pixels, from which a card is built. */
const AHEAD = 1_200;
const near = reactive(new Set<string>());
let observer: IntersectionObserver | null = null;

function observerOf(el: HTMLElement): IntersectionObserver {
  observer ??= new IntersectionObserver(
    (seen) => {
      for (const e of seen) if (e.isIntersecting) near.add((e.target as HTMLElement).dataset.item ?? "");
    },
    // The panel scrolls, not the page.
    { root: el.closest(".overflow-auto"), rootMargin: `${AHEAD}px 0px` },
  );
  return observer;
}

const vFar: ObjectDirective<HTMLElement> = {
  mounted: (el) => observerOf(el).observe(el),
  beforeUnmount: (el) => observer?.unobserve(el),
};
/** Without an observer (tests), every card is built. */
const observing = typeof IntersectionObserver !== "undefined";

watch(() => `${store.projectId}\n${doc.value?.id ?? ""}`, () => near.clear(), { flush: "sync" });
onUnmounted(() => observer?.disconnect());

const page = ref<HTMLElement | null>(null);

// A search leads to an item, wherever it is in its document.
watch(
  () => [store.reveal, doc.value],
  async () => {
    const id = store.reveal?.id;
    if (!id || isSecond.value) return;
    await nextTick();
    const card = page.value?.querySelector(`[data-item="${CSS.escape(id)}"]`);
    if (!card) return;
    store.reveal = null;
    card.scrollIntoView({ block: "start" });
  },
  { immediate: true },
);

/** Document title: editable in place (PUT /api/docspec/<id>). */
const titleDraft = ref("");
const titleEditing = ref(false);
const secEditing = ref("");

function startTitleEdit(): void {
  if (docSynthetic.value || !can("author") || locked.value) return;
  titleDraft.value = doc.value?.title ?? "";
  titleEditing.value = true;
}

async function saveTitle(): Promise<void> {
  // Enter closes the field, which then loses the focus: once is enough.
  if (!titleEditing.value) return;
  titleEditing.value = false;
  const t = titleDraft.value.trim();
  if (!t || t === doc.value?.title || isSecond.value) return;
  try {
    await api.putDocspec(store.docId, { id: store.docId, title: t });
    store.status = `Document title: "${t}"`;
    await refreshDoc();
  } catch (err) {
    store.status = `Title rejected: ${err instanceof Error ? err.message : String(err)}`;
  }
}

// A title being written belongs to its document: elsewhere, it is dropped.
watch([() => store.projectId, docId], () => {
  titleEditing.value = false;
  secEditing.value = "";
});

/** Section titles editable in place: clicking the <h2> then Enter/blur
 * queues a PENDING `section` field change for ALL the section's items
 * (Ctrl+S persists), Escape cancels. */
const secDraft = ref("");

function startSecEdit(name: string): void {
  if (docSynthetic.value || !can("author") || locked.value || isSecond.value) return;
  secEditing.value = name;
  secDraft.value = name;
}

function saveSecEdit(): void {
  const old = secEditing.value;
  secEditing.value = "";
  if (!old) return;
  const name = secDraft.value.trim();
  if (!name || name === old) return;
  pushSectionRename(old, name, docId.value);
  store.status = `Section "${old}" -> "${name}" (PENDING — Ctrl+S)`;
}

// ---- v0.1.7: inline compare mode (JSON redline, Oxynote style) ----
/** The comparison belongs to the main panel and to the document it was asked
 * for: the other panel shows its own document, untouched. */
const compare = computed(() => (!isSecond.value && store.compare?.docId === docId.value ? store.compare : null));
/** Past state: the whole page is read-only. */
const locked = computed(() => compare.value?.baselineView ?? false);
const cmpCounts = computed(() => compare.value?.data?.counts ?? null);
const changedMap = computed(() => {
  const m = new Map<string, CompareChanged>();
  for (const c of compare.value?.data?.changed ?? []) m.set(c.id, c);
  return m;
});
const addedSet = computed(() => new Set((compare.value?.data?.added ?? []).map((a) => a.id)));
/** Items removed between the baseline and the current state — absent
 * from the current sections, rendered in a dedicated area. */
const removedRows = computed<ItemDto[]>(() =>
  (compare.value?.data?.removed ?? []).map((r) => ({
    id: r.id,
    kind: r.kind,
    uid: r.id,
    title: r.title,
    status: "removed",
    revision: 0,
    owner: "",
    doc: store.docId,
    section: r.section ?? "",
    context: "",
  })),
);

/** Diff state of a card: added (green), changed (badges + word-by-word
 * segments), otherwise normal editing. In "Baseline state" view, the
 * inserted segments are hidden (read-only of the old text). */
function cmpFor(id: string): CmpInfo | undefined {
  if (!compare.value?.data) return undefined;
  const ch = changedMap.value.get(id);
  if (ch) {
    return {
      state: "changed",
      fields: ch.fields,
      segments: compare.value.baselineView ? ch.segments.filter((s) => s.op !== "insert") : ch.segments,
    };
  }
  if (addedSet.value.has(id)) return { state: "added" };
  return undefined;
}

/** Text of a card that is not built yet: the one that the card would show. */
function farText(item: CardItem): string {
  const segments = cmpFor(item.id)?.segments;
  return segments?.length ? segments.map((s) => s.text).join("") : (item.body_md ?? "");
}
</script>

<template>
  <div class="pb-10">
    <!-- v0.1.7: sober compare banner (baseline -> worktree) -->
    <div v-if="compare && !isSecond" class="cmp-banner mx-auto mt-4 flex w-full max-w-[860px] flex-wrap items-center gap-2 rounded border border-accent/40 bg-accent-soft px-3 py-2 text-xs">
      <span class="font-semibold text-accent">Compare: {{ compare.from }} → {{ compare.to }}</span>
      <span class="cmp-counts text-ink-soft">+{{ cmpCounts?.added ?? 0 }} added · -{{ cmpCounts?.removed ?? 0 }} removed · ~{{ cmpCounts?.changed ?? 0 }} changed</span>
      <button class="cmp-baseline-toggle rounded border border-line bg-surface px-2 py-0.5 text-ink-soft" @click="compare.baselineView = !compare.baselineView">
        {{ compare.baselineView ? "Compare" : "Baseline state (read-only)" }}
      </button>
      <a class="cmp-pdf rounded border border-line bg-surface px-2 py-0.5 text-ink-soft" :href="api.redlineUrl(store.docId, compare.from, compare.to)" target="_blank">Export PDF Redline</a>
      <button class="cmp-exit ml-auto rounded bg-accent px-2 py-0.5 text-white" @click="exitCompare">Exit</button>
    </div>
    <!-- v0.1.6: centered white page (max-width 860px, light shadow,
         document margins) — visual parity with the exported PDF. -->
    <div ref="page" class="docpage mx-auto mt-6 w-full max-w-[860px] rounded-lg px-12 py-10 shadow-[0_2px_16px_rgba(15,23,42,0.08)]">
      <input
        v-if="titleEditing && !isSecond"
        v-model="titleDraft"
        aria-label="Document title"
        class="doctitle-edit w-full bg-transparent text-2xl font-bold outline-none"
        @keydown.enter="saveTitle"
        @blur="saveTitle"
        @keydown.escape="titleEditing = false"
      />
      <h1 v-else class="doctitle cursor-pointer text-2xl font-bold" :title="isSecond ? '' : 'Click to edit the title'" @click="!isSecond && startTitleEdit()">
        {{ doc?.title ?? "" }}
      <!-- v0.1.11 — synthetic document: explicit read-only -->
      <span v-if="(docSynthetic || !can('author')) && !isSecond" class="synthetic-badge mr-2 rounded border border-line bg-surface px-1.5 py-0.5 text-[10px] uppercase tracking-wide text-ink-soft">Read-only</span></h1>
      <p class="text-xs text-ink-soft">{{ docId }}<template v-if="can('author')"> — reading width, in-place editing</template></p>

      <section v-for="sec in grouped" :key="sec.name">
        <input
          v-if="secEditing === sec.name"
          v-model="secDraft"
          aria-label="Section name"
          :ref="(el) => (el as HTMLInputElement | null)?.focus()"
          class="secedit mt-6 w-full border-b border-accent bg-transparent pb-1 text-sm font-semibold uppercase tracking-wide text-ink-soft outline-none"
          @keydown.enter="saveSecEdit"
          @blur="saveSecEdit"
          @keydown.escape="secEditing = ''"
        />
        <h2
          v-else
          class="sechdr mt-6 cursor-text border-b border-line pb-1 text-sm font-semibold uppercase tracking-wide text-ink-soft"
          title="Click to rename the section"
          @click="startSecEdit(sec.name)"
        >{{ sec.name }}</h2>
        <template v-for="it in sec.items" :key="it.id">
          <!-- In "Baseline state" view, items added since the baseline
               are hidden (they did not exist yet). -->
          <template v-if="!compare?.baselineView || !addedSet.has(it.id)">
            <ItemCard v-if="near.has(it.id) || !observing" :data-item="it.id" :item="it" :side="props.side" :cmp="cmpFor(it.id)" :locked="locked" />
            <div v-else v-far :data-item="it.id" class="farcard my-4 py-2 pb-20 pl-3 pr-1">
              <p class="font-semibold">{{ uidOf(it.id) }} {{ it.title }}</p>
              <p class="whitespace-pre-line text-sm">{{ farText(it) }}</p>
            </div>
          </template>
        </template>
      </section>

      <!-- v0.1.7: items removed between the baseline and the current state -->
      <section v-if="compare && removedRows.length" class="mt-8">
        <h2 class="sechdr mt-6 border-b border-line pb-1 text-sm font-semibold uppercase tracking-wide text-ink-soft">Removed in "{{ compare.from }}"</h2>
        <ItemCard v-for="r in removedRows" :key="r.id" :item="r" :side="props.side" :cmp="{ state: 'removed' }" />
      </section>

      <p v-if="grouped.length === 0" class="pt-10 text-sm text-ink-soft">No items in this document.</p>
    </div>
  </div>
</template>

<style scoped>
/* White page — parity with the exported PDF (paper), dark ink on it whatever
 * the theme of the system. */
.docpage {
  background: #ffffff;
}
</style>
