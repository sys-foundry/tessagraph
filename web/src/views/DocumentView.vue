<script setup lang="ts">
import { computed, ref } from "vue";
import { docSynthetic, exitCompare, pushSectionRename, refreshDoc, store, type CmpInfo } from "../store";
import { api, type ItemDto, type CompareChanged } from "../api";
import ItemCard from "../components/ItemCard.vue";

type CardItem = ItemDto & { body_md?: string };

const props = defineProps<{ side?: "main" | "second" | undefined }>();

const isSecond = computed(() => props.side === "second");
const doc = computed(() => (isSecond.value ? store.split.doc : store.doc));
const docId = computed(() => (isSecond.value ? store.split.docId : store.docId));

const sections = computed(() => doc.value?.sections ?? []);

/** Corps markdown : cache partagé du store (chargé par refreshDoc via
 * `/api/item/<id>` — le Ctrl+S recharge ensuite tout). */
const cardItems = computed<CardItem[]>(() =>
  sections.value.flatMap((s) => s.items.map((i) => ({ ...i, body_md: store.bodies[i.id] ?? "" }))),
);
const grouped = computed(() =>
  sections.value.map((s) => ({
    name: s.name,
    items: cardItems.value.filter((i) => s.items.some((raw) => raw.id === i.id)),
  })),
);

/** Titre du document : éditable en place (PUT /api/docspec/<id>). */
const titleDraft = ref("");
const titleEditing = ref(false);

function startTitleEdit(): void {
  if (docSynthetic.value) return;
  titleDraft.value = doc.value?.title ?? "";
  titleEditing.value = true;
}

async function saveTitle(): Promise<void> {
  titleEditing.value = false;
  const t = titleDraft.value.trim();
  if (!t || t === doc.value?.title || isSecond.value) return;
  try {
    await api.putDocspec(store.docId, { id: store.docId, title: t });
    store.status = `Titre du document : « ${t} »`;
    await refreshDoc();
  } catch (err) {
    store.status = `Titre refusé : ${err instanceof Error ? err.message : String(err)}`;
  }
}

/** Titres de section éditables en place : clic sur le <h2> → Entrée/blur
 * met en file PENDING le changement de champ `section` pour TOUS les
 * objets de la section (Ctrl+S persiste), Échap annule. */
const secEditing = ref("");
const secDraft = ref("");

function startSecEdit(name: string): void {
  if (docSynthetic.value) return;
  if (isSecond.value) return;
  secEditing.value = name;
  secDraft.value = name;
}

function saveSecEdit(): void {
  const old = secEditing.value;
  secEditing.value = "";
  if (!old) return;
  const name = secDraft.value.trim();
  if (!name || name === old) return;
  pushSectionRename(old, name);
  store.status = `Section « ${old} » → « ${name} » (PENDING — Ctrl+S)`;
}

// ---- v0.1.7 : mode Comparaison inline (redline JSON, façon Oxynote) ----
const compare = computed(() => store.compare);
const cmpCounts = computed(() => compare.value?.data?.counts ?? null);
const changedMap = computed(() => {
  const m = new Map<string, CompareChanged>();
  for (const c of compare.value?.data?.changed ?? []) m.set(c.id, c);
  return m;
});
const addedSet = computed(() => new Set((compare.value?.data?.added ?? []).map((a) => a.id)));
/** Objets supprimés entre la baseline et l'état courant — absents des
 * sections courantes, rendus dans une zone dédiée. */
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

/** État de diff d'une carte : ajouté (vert), modifié (badges + segments
 * mot-à-mot), sinon édition normale. En vue « État baseline », les
 * segments insérés sont masqués (lecture seule de l'ancien texte). */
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
</script>

<template>
  <div class="pb-10">
    <!-- v0.1.7 : bandeau de comparaison sobre (baseline → worktree) -->
    <div v-if="compare && !isSecond" class="cmp-banner mx-auto mt-4 flex w-full max-w-[860px] flex-wrap items-center gap-2 rounded border border-accent/40 bg-accent-soft px-3 py-2 text-xs">
      <span class="font-semibold text-accent">Comparaison : {{ compare.from }} → {{ compare.to }}</span>
      <span class="cmp-counts text-ink-soft">+{{ cmpCounts?.added ?? 0 }} ajoutés · -{{ cmpCounts?.removed ?? 0 }} supprimés · ~{{ cmpCounts?.changed ?? 0 }} modifiés</span>
      <button class="cmp-baseline-toggle rounded border border-line bg-surface px-2 py-0.5 text-ink-soft" @click="compare.baselineView = !compare.baselineView">
        {{ compare.baselineView ? "Comparer" : "État baseline (lecture seule)" }}
      </button>
      <a class="cmp-pdf rounded border border-line bg-surface px-2 py-0.5 text-ink-soft" :href="api.redlineUrl(store.docId, compare.from, compare.to)" target="_blank">Exporter PDF Redline</a>
      <button class="cmp-exit ml-auto rounded bg-accent px-2 py-0.5 text-white" @click="exitCompare">Quitter</button>
    </div>
    <!-- v0.1.6 : page blanche centrée (max-width 860px, ombre légère,
         marges de document) — parité visuelle avec le PDF exporté. -->
    <div class="docpage mx-auto mt-6 w-full max-w-[860px] rounded-lg px-12 py-10 shadow-[0_2px_16px_rgba(15,23,42,0.08)]">
      <input
        v-if="titleEditing && !isSecond"
        v-model="titleDraft"
        aria-label="Titre du document"
        class="doctitle-edit w-full bg-transparent text-2xl font-bold outline-none"
        @keydown.enter="saveTitle"
        @blur="saveTitle"
        @keydown.escape="titleEditing = false"
      />
      <h1 v-else class="doctitle cursor-pointer text-2xl font-bold" :title="isSecond ? '' : 'Cliquer pour éditer le titre'" @click="!isSecond && startTitleEdit()">
        {{ doc?.title ?? "" }}
      
      <!-- v0.1.11 — document synthétisé : lecture seule explicite -->
      <span v-if="docSynthetic && !isSecond" class="synthetic-badge mr-2 rounded border border-line bg-surface px-1.5 py-0.5 text-[10px] uppercase tracking-wide text-ink-soft">Lecture seule</span></h1>
      <p class="text-xs text-ink-soft">{{ docId }} — largeur de lecture, édition en place</p>

      <section v-for="sec in grouped" :key="sec.name">
        <input
          v-if="secEditing === sec.name"
          v-model="secDraft"
          aria-label="Nom de la section"
          :ref="(el) => (el as HTMLInputElement | null)?.focus()"
          class="secedit mt-6 w-full border-b border-accent bg-transparent pb-1 text-sm font-semibold uppercase tracking-wide text-ink-soft outline-none"
          @keydown.enter="saveSecEdit"
          @blur="saveSecEdit"
          @keydown.escape="secEditing = ''"
        />
        <h2
          v-else
          class="sechdr mt-6 cursor-text border-b border-line pb-1 text-sm font-semibold uppercase tracking-wide text-ink-soft"
          title="Cliquer pour renommer la section"
          @click="startSecEdit(sec.name)"
        >{{ sec.name }}</h2>
        <template v-for="it in sec.items" :key="it.id">
          <!-- En vue « État baseline », les objets ajoutés depuis la baseline
               sont masqués (ils n'existaient pas encore). -->
          <ItemCard v-if="!compare?.baselineView || !addedSet.has(it.id)" :item="it" :side="props.side" :cmp="cmpFor(it.id)" />
        </template>
      </section>

      <!-- v0.1.7 : objets supprimés entre la baseline et l'état courant -->
      <section v-if="compare && removedRows.length" class="mt-8">
        <h2 class="sechdr mt-6 border-b border-line pb-1 text-sm font-semibold uppercase tracking-wide text-ink-soft">Supprimés dans « {{ compare.from }} »</h2>
        <ItemCard v-for="r in removedRows" :key="r.id" :item="r" :side="props.side" :cmp="{ state: 'removed' }" />
      </section>

      <p v-if="cardItems.length === 0" class="pt-10 text-sm text-ink-soft">Aucun objet dans ce document.</p>
    </div>
  </div>
</template>

<style scoped>
/* Page blanche du document — parité avec le PDF exporté (papier). */
.docpage {
  background: #ffffff;
}
@media (prefers-color-scheme: dark) {
  .docpage {
    background: #1e293b;
  }
}
</style>
