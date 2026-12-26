<script setup lang="ts">
import { computed, nextTick, onMounted, ref } from "vue";
import { addWorkspaceNode, allNodeDocs, doctreePaths, loadCompare, moveDocToNode, openDoc, store, switchProject } from "../store";
import { api, type TraceAnalysis, type BaselineRowDto } from "../api";
import WorkspaceNode from "./WorkspaceNode.vue";

/** Sidebar gauche Oxynote — v0.1.8 « Workspaces » : arbre RÉCURSIF de
 * espaces/sous-espaces (composant WorkspaceNode, /api/doctree format
 * `nodes`, rétrocompatible avec l'ancien `folders`), déplacement d'un
 * document vers n'importe quel chemin de l'arbre, suppression sans perte ;
 * clic sur une baseline → mode Comparaison inline dans la Vue Document
 * (v0.1.7). */
const wsOpen = ref(true);
const kindsOpen = ref(true);
const baseOpen = ref(true);
const addingNode = ref(false);
const addingParent = ref("");
const newNodeName = ref("");
const newNodeInput = ref<HTMLInputElement | null>(null);
const lastHover = ref("");
const newName = ref("");
const trace = ref<TraceAnalysis | null>(null);
const baselines = ref<BaselineRowDto[]>([]);

const projectName = computed(() => store.boot?.project?.name ?? "Projet");
const kindCounts = computed(() => Object.entries(store.boot?.kind_counts ?? {}));
const paths = computed(() => doctreePaths());
const unclassified = computed(() => {
  const ranked = allNodeDocs();
  return (store.boot?.docs ?? []).filter((d) => !ranked.has(d.id));
});

async function reloadBaselines(): Promise<void> {
  const r = await api.baselines().catch(() => null);
  if (r) baselines.value = r.rows;
}

onMounted(async () => {
  trace.value = await api.trace().catch(() => null);
  await reloadBaselines();
});

function filterKind(kind: string): void {
  store.kindFilter = kind;
  store.gridScope = "all"; // v0.1.7 : un type est transverse → tous les objets
  store.view = "grid";
}

/** + Espace (racine) ou + Dossier (dans l'espace survolé, racine sinon). */
function startNode(parentId: string): void {
  addingParent.value = parentId;
  addingNode.value = true;
  void nextTick(() => newNodeInput.value?.focus());
}

async function createNode(): Promise<void> {
  const name = newNodeName.value.trim();
  addingNode.value = false;
  if (!name) return;
  await addWorkspaceNode(addingParent.value, name);
  store.status = `Espace « ${name} » ajouté`;
  newNodeName.value = "";
}

/** Déplace un document (select → n'importe quel chemin de l'arbre). */
async function moveDoc(docId: string, ev: Event): Promise<void> {
  const target = (ev.target as HTMLSelectElement).value;
  await moveDocToNode(docId, target);
  store.status = target
    ? `${docId} déplacé vers « ${paths.value.find((p) => p.id === target)?.label ?? target} »`
    : `${docId} sorti vers « Non classés »`;
}

/** v0.1.7 — clic baseline → mode Comparaison inline (baseline → worktree). */
async function activateCompare(name: string): Promise<void> {
  try {
    await loadCompare(name);
    store.view = "document";
    store.status = `Comparaison : ${name} → worktree`;
  } catch (err) {
    store.status = `Comparaison impossible : ${err instanceof Error ? err.message : String(err)}`;
  }
}

async function addBaseline(): Promise<void> {
  const name = newName.value.trim();
  if (!name) {
    store.status = "Baseline : indiquer un nom";
    return;
  }
  try {
    await api.createBaseline(name);
    newName.value = "";
    store.status = `Baseline « ${name} » créée`;
    await reloadBaselines();
  } catch (err) {
    store.status = `Baseline impossible : ${err instanceof Error ? err.message : String(err)}`;
  }
}
</script>

<template>
  <aside class="oxyside flex w-[250px] shrink-0 flex-col border-r border-line bg-canvas text-sm">
    <!-- En-tête Projet / Workspace -->
    <div class="sidehead shrink-0 border-b border-line px-4 py-3">
      <!-- v0.1.11 — sélecteur de projet + création (mode multi) -->
      <select
        aria-label="Projet actif"
        class="projectselect mb-1 w-full rounded border border-line bg-surface px-2 py-1 text-[13px] font-semibold"
        :value="(store.projectGuard, store.projectId)"
        @change="switchProject(($event.target as HTMLSelectElement).value)"
      >
        <option v-for="p in store.projects" :key="p.id" :value="p.id">{{ p.name }}</option>
      </select>
      <button
        v-if="store.multiProjectMode"
        class="newproject mb-1 w-full rounded border border-line bg-surface px-2 py-1 text-[11px] text-ink-soft hover:bg-accent-soft"
        @click="store.projectModalOpen = true"
      >+ Projet</button>
      <p class="sideproject truncate text-[13px] font-semibold">{{ projectName }}</p>
      <button
        class="kbd-ctrl mt-1 flex w-full items-center justify-between rounded px-2 py-1 text-[11px] text-ink-soft hover:bg-accent-soft"
        @click="store.searchOpen = true"
      >
        <span>Rechercher…</span>
        <span class="font-mono">Ctrl+K</span>
      </button>
    </div>

    <div class="min-h-0 flex-1 overflow-auto px-2 py-2">
      <!-- v0.1.8 — Workspaces (arbre récursif /api/doctree) -->
      <button class="sechead flex w-full items-center gap-1 rounded px-2 py-1 text-[11px] font-semibold uppercase tracking-wide text-ink-soft hover:bg-accent-soft" @click="wsOpen = !wsOpen">
        <span>{{ wsOpen ? "▾" : "▸" }}</span> Workspaces
      </button>
      <div v-show="wsOpen">
        <WorkspaceNode
          v-for="n in store.doctree.nodes"
          :key="n.id"
          :node="n"
          :depth="0"
          @hovered="lastHover = $event"
        />
        <p v-if="store.doctree.nodes.length === 0" class="pl-4 text-[11px] text-ink-soft">aucun espace</p>
        <div v-if="addingNode" class="ml-4 flex items-center gap-1">
          <input
            v-model="newNodeName"
            ref="newNodeInput"
            aria-label="Nom de l'espace"
            class="folder-name h-6 min-w-0 flex-1 rounded border border-line bg-surface px-2 text-xs outline-none focus:border-accent"
            placeholder="nom"
            @keydown.enter="createNode"
            @keydown.escape="addingNode = false"
            @blur="createNode"
          />
        </div>
        <div v-else class="flex items-center gap-1">
          <button class="addfolder ml-4 rounded px-2 py-0.5 text-[11px] text-accent hover:bg-accent-soft" data-testid="ws-add-space" @click="startNode('')">+ Espace</button>
          <button
            class="addfolder rounded px-2 py-0.5 text-[11px] text-accent hover:bg-accent-soft"
            data-testid="ws-add-folder"
            :title="lastHover ? 'Sous-espace dans « ' + (paths.find((p) => p.id === lastHover)?.label ?? lastHover) + ' »' : 'Espace à la racine (survolez un espace pour l’y imbriquer)'"
            @click="startNode(lastHover)"
          >+ Dossier</button>
        </div>
        <!-- Documents non classés, sous les espaces -->
        <p class="mt-2 pl-2 text-[11px] font-semibold uppercase tracking-wide text-ink-soft">Non classés</p>
        <div v-for="d in unclassified" :key="d.id" class="group flex items-center">
          <button
            class="docrow min-w-0 flex-1 truncate rounded py-0.5 pl-4 pr-1 text-left text-xs hover:bg-accent-soft"
            :class="{ 'bg-accent-soft font-medium text-accent': d.id === store.docId }"
            @click="openDoc(d.id)"
          >{{ d.id }} · {{ d.title }}</button>
          <select class="docmove mr-1 h-5 w-20 shrink-0 rounded border border-line bg-surface text-[10px] text-ink-soft" aria-label="Déplacer le document" :title="'Déplacer ' + d.id" @click.stop @change="moveDoc(d.id, $event)">
            <option value="">→ Non classés</option>
            <option v-for="p in paths" :key="p.id" :value="p.id">→ {{ p.label }}</option>
          </select>
        </div>
        <p v-if="unclassified.length === 0" class="pl-4 text-[11px] text-ink-soft">tous rangés</p>
      </div>

      <!-- Artefacts (pliable) — clic → Vue Grille filtrée (tous objets) -->
      <button class="sechead mt-2 flex w-full items-center gap-1 rounded px-2 py-1 text-[11px] font-semibold uppercase tracking-wide text-ink-soft hover:bg-accent-soft" @click="kindsOpen = !kindsOpen">
        <span>{{ kindsOpen ? "▾" : "▸" }}</span> Artefacts
      </button>
      <div v-show="kindsOpen">
        <button v-for="[kind, n] in kindCounts" :key="kind" class="kindrow flex w-full items-center rounded px-4 py-0.5 text-left text-[13px] hover:bg-accent-soft" @click="filterKind(kind)">
          <span class="truncate">{{ kind }}</span>
          <span class="kindcount ml-auto text-xs text-ink-soft">{{ n }}</span>
        </button>
        <p class="pl-4 text-[11px] text-ink-soft">Clic : grille filtrée.</p>
      </div>
    </div>

    <!-- Baselines & Traçabilité (pliable, en bas) -->
    <div class="shrink-0 border-t border-line px-2 py-2">
      <button class="sechead flex w-full items-center gap-1 rounded px-2 py-1 text-[11px] font-semibold uppercase tracking-wide text-ink-soft hover:bg-accent-soft" @click="baseOpen = !baseOpen">
        <span>{{ baseOpen ? "▾" : "▸" }}</span> Baselines &amp; Traçabilité
      </button>
      <div v-show="baseOpen" class="ml-1">
        <!-- v0.1.7 : clic baseline → Comparaison inline dans la Vue Document -->
        <button
          v-for="b in baselines" :key="b.name"
          class="baseline-row block w-full truncate rounded px-2 py-0.5 text-left text-xs text-ink-soft hover:bg-accent-soft"
          :title="'Comparer ' + b.name + ' → worktree'"
          @click="activateCompare(b.name)"
        >◇ {{ b.name }}</button>
        <p v-if="baselines.length === 0" class="px-2 text-xs text-ink-soft">aucune</p>
        <div class="flex items-center gap-1 px-1">
          <input v-model="newName" aria-label="Nom de la baseline" class="baseline-name h-6 min-w-0 flex-1 rounded border border-line bg-surface px-2 text-xs outline-none focus:border-accent" placeholder="nom (ex. rev-a)" @keydown.enter="addBaseline" />
          <button class="subbtn shrink-0 text-accent" @click="addBaseline">+ Baseline</button>
        </div>
        <p v-if="trace" class="trace-sum mt-1 flex flex-wrap items-center gap-1 px-2 text-[11px] text-ink-soft">
          <span class="trace-badge rounded bg-accent-soft px-1.5">cycles : {{ trace.cycles.length }}</span>
          <span class="trace-badge rounded bg-accent-soft px-1.5">orphelins : {{ trace.orphans.length }}</span>
        </p>
      </div>
    </div>
  </aside>
</template>
