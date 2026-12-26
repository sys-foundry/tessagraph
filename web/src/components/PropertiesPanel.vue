<script setup lang="ts">
import { watch, reactive, computed, ref } from "vue";
import { store, selectedItem, pushEdit, pushAttr, removeLink, pushLinks } from "../store";
import { api, type HistoryDto, type CommentsDto } from "../api";

/** Panneau droit à onglets — v0.1.5 : Propriétés / Revue / Historique,
 * réellement alimentés (liens sortants, commentaires, history). */
const tab = ref<"props" | "review" | "hist">("props");

const form = reactive({ title: "", status: "", context: "", owner: "", section: "" });

watch(
  () => [store.selectedId, tab.value],
  () => {
    const it = selectedItem.value;
    form.title = it?.title ?? "";
    form.status = it?.status ?? "";
    form.context = it?.context ?? "";
    form.owner = it?.owner ?? "";
    form.section = it?.section ?? "";
    if (tab.value === "review") void loadComments();
    if (tab.value === "hist") void loadHistory();
  },
  { immediate: true },
);

function edit(field: keyof typeof form): void {
  const it = selectedItem.value;
  if (!it || it.readonly) return;
  if (form[field] === it[field as keyof typeof it]) return;
  pushEdit(it.id, field, form[field], it.revision);
}

// ---- Revue : décisions + commentaires -----------------------------------
const comments = ref<CommentsDto | null>(null);
const newComment = ref("");

async function loadComments(): Promise<void> {
  const it = selectedItem.value;
  comments.value = it ? await api.comments(it.id).catch(() => null) : null;
}

function decide(kind: "relu" | "approve" | "refuse"): void {
  const it = selectedItem.value;
  if (!it || it.readonly) return;
  pushAttr(it.id, { review: kind });
  store.status = `Décision « ${kind} » mise en file`;
}

async function sendComment(): Promise<void> {
  const it = selectedItem.value;
  const body = newComment.value.trim();
  if (!it || !body) return;
  try {
    await api.addComment({ item: it.id, actor: "local", body });
    newComment.value = "";
    store.status = "Commentaire ajouté";
    await loadComments();
  } catch (err) {
    store.status = `Commentaire refusé : ${err instanceof Error ? err.message : String(err)}`;
  }
}

// ---- Historique ----------------------------------------------------------
const history = ref<HistoryDto | null>(null);

async function loadHistory(): Promise<void> {
  const it = selectedItem.value;
  history.value = it ? await api.history(it.id).catch(() => null) : null;
}

const links = computed(() => selectedItem.value?.links ?? []);
const attrs = computed(() => Object.entries(selectedItem.value?.attrs ?? {}));
</script>

<template>
  <aside class="flex w-72 shrink-0 flex-col border-l border-line bg-surface text-sm">
    <div class="flex shrink-0 border-b border-line text-xs">
      <button class="rtab flex-1 py-2" :class="{ 'border-b-2 border-accent font-semibold text-accent': tab === 'props' }" @click="tab = 'props'">Propriétés</button>
      <button class="rtab flex-1 py-2" :class="{ 'border-b-2 border-accent font-semibold text-accent': tab === 'review' }" @click="tab = 'review'">Revue</button>
      <button class="rtab flex-1 py-2" :class="{ 'border-b-2 border-accent font-semibold text-accent': tab === 'hist' }" @click="tab = 'hist'">Historique</button>
    </div>

    <div class="min-h-0 flex-1 overflow-auto px-3 py-3 text-xs">
      <template v-if="selectedItem">
        <!-- Propriétés -->
        <template v-if="tab === 'props'">
          <h2 class="flex items-center gap-2 text-sm font-semibold">
            {{ selectedItem.id }}
            <span v-if="selectedItem.readonly" class="rounded bg-warn/10 px-1.5 py-0.5 text-[10px] text-warn">CSV — lecture seule</span>
          </h2>
          <label for="prop-title" class="mt-2 block text-ink-soft">Titre</label>
          <input id="prop-title" class="propin mt-0.5" :readonly="selectedItem.readonly" v-model="form.title" @change="edit('title')" />
          <label for="prop-status" class="mt-2 block text-ink-soft">Statut</label>
          <select id="prop-status" class="propin mt-0.5" :disabled="selectedItem.readonly" v-model="form.status" @change="edit('status')">
            <option v-for="s in store.boot?.statuses ?? []" :key="s" :value="s">{{ s }}</option>
          </select>
          <label for="prop-context" class="mt-2 block text-ink-soft">Contexte</label>
          <input id="prop-context" class="propin mt-0.5" :readonly="selectedItem.readonly" v-model="form.context" @change="edit('context')" />
          <label for="prop-owner" class="mt-2 block text-ink-soft">Responsable</label>
          <input id="prop-owner" class="propin mt-0.5" :readonly="selectedItem.readonly" v-model="form.owner" @change="edit('owner')" />
          <label for="prop-section" class="mt-2 block text-ink-soft">Section</label>
          <input id="prop-section" class="propin mt-0.5" :readonly="selectedItem.readonly" v-model="form.section" @change="edit('section')" />
          <h3 class="mt-3 text-xs font-semibold uppercase tracking-wide text-ink-soft">Attributs</h3>
          <p v-for="[k, v] in attrs" :key="k" class="mt-0.5 break-all text-ink-soft"><b class="text-ink">{{ k }}</b> : {{ v }}</p>
          <h3 class="mt-3 text-xs font-semibold uppercase tracking-wide text-ink-soft">Liens sortants</h3>
          <div v-for="l in links" :key="l.rel + l.to" class="mt-0.5 flex items-center gap-1">
            <button class="linkgo flex-1 truncate rounded px-1 text-left text-accent hover:bg-accent-soft" :title="'Ouvrir ' + l.to" @click="store.selectedId = l.to">{{ l.rel }} → {{ l.to }}</button>
            <button v-if="!selectedItem.readonly" class="h-5 w-5 rounded text-ink-soft hover:bg-accent-soft" :title="'Retirer ' + l.rel" @click="removeLink(selectedItem!.id, l.rel, l.to)">×</button>
          </div>
          <p v-if="links.length === 0" class="text-ink-soft">aucun lien</p>
          <div v-if="!selectedItem.readonly && store.split.open" class="mt-2">
            <button class="subbtn text-accent" @click="store.split.selectedId && pushLinks(selectedItem!.id, store.linkRels[0]?.rel ?? 'derived_from', store.split.selectedId)">+ Lier vers la sélection B</button>
          </div>
        </template>

        <!-- Revue -->
        <template v-else-if="tab === 'review'">
          <h2 class="text-sm font-semibold">{{ selectedItem.id }}</h2>
          <div class="mt-2 flex gap-1">
            <button class="dec-relu subbtn flex-1" @click="decide('relu')">Relu</button>
            <button class="dec-approve subbtn flex-1 text-accent" @click="decide('approve')">Approuver</button>
            <button class="dec-refuse subbtn flex-1 text-warn" @click="decide('refuse')">Refuser</button>
          </div>
          <h3 class="mt-3 text-xs font-semibold uppercase tracking-wide text-ink-soft">Commentaires</h3>
          <div v-for="t in comments?.threads ?? []" :key="String(t.uid ?? t.body)" class="cmt mt-1 rounded border border-line bg-canvas px-2 py-1">
            <span class="font-medium">{{ t.author ?? "?" }}</span>
            <span class="ml-1 text-ink-soft">{{ t.body }}</span>
          </div>
          <p v-if="(comments?.threads ?? []).length === 0" class="text-ink-soft">aucun commentaire</p>
          <textarea v-model="newComment" aria-label="Nouveau commentaire" class="newcmt mt-2 min-h-[2.4rem] w-full rounded border border-line bg-canvas px-2 py-1 outline-none focus:border-accent" placeholder="Nouveau commentaire…" />
          <button class="cmtsubmit mt-1 w-full rounded bg-accent px-2 py-1 text-white" @click="sendComment">Publier</button>
        </template>

        <!-- Historique -->
        <template v-else>
          <h2 class="text-sm font-semibold">{{ selectedItem.id }}</h2>
          <div v-for="(r, k) in history?.revisions ?? []" :key="k" class="histrow mt-1 rounded border border-line bg-canvas px-2 py-1">
            <span class="font-medium">r{{ r.revision ?? k }}</span>
            <span v-if="r.actor" class="ml-1">{{ r.actor }}</span>
            <span v-if="r.at" class="ml-1 text-ink-soft">{{ r.at }}</span>
          </div>
          <p v-if="(history?.revisions ?? []).length === 0" class="hist-empty mt-1 text-ink-soft">aucune révision enregistrée</p>
        </template>
      </template>

      <p v-else class="text-ink-soft">Sélectionner un objet pour voir ses propriétés.</p>
    </div>
  </aside>
</template>
