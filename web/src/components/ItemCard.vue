<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { store, pushEdit, applyLocal, pushAttr, moveItem, uidOf, type CmpInfo } from "../store";
import { useEditor, EditorContent } from "@tiptap/vue-3";
import StarterKit from "@tiptap/starter-kit";
import { Markdown } from "@tiptap/markdown";
import { TableKit } from "@tiptap/extension-table";
import type { ItemDto } from "../api";

const props = defineProps<{
  item: ItemDto & { body_md?: string };
  side?: "main" | "second" | undefined;
  /** v0.1.7 — état de diff (mode Comparaison inline) : added | removed |
   * changed (badges + segments mot-à-mot). Absent = édition normale. */
  cmp?: CmpInfo | undefined;
}>();

const isSelected = computed(
  () => props.item.id === (props.side === "second" ? store.split.selectedId : store.selectedId),
);
function select(): void {
  if (props.side === "second") store.split.selectedId = props.item.id;
  else store.selectedId = props.item.id;
}

const rationale = computed({
  get: () => props.item.attrs?.rationale ?? "",
  set: (v: string) => {
    if (props.item.readonly) return;
    pushAttr(props.item.id, { rationale: v });
  },
});

function onRationale(ev: Event): void {
  rationale.value = (ev.target as HTMLTextAreaElement).value;
}

let suppress = false;

/** Menu d'outils contextuel : visible seulement éditeur actif + sélection. */
const active = ref(false);
const hasSel = ref(false);

/** Collage Excel/Word : les <table> sont CONSERVÉS (WYSIWYG) — seul le
 * HTML bureautique hors tableaux est aplati en texte. */
function cleanPaste(html: string): string {
  if (/<table[\s>]/i.test(html)) return html;
  const doc = new DOMParser().parseFromString(html, "text/html");
  return doc.body.textContent ?? "";
}

const editor = useEditor({
  extensions: [StarterKit, Markdown, ...(TableKit ? [TableKit] : [])],
  content: props.item.body_md ?? "",
  editorProps: {
    transformPastedHTML: cleanPaste,
  },
  onFocus() {
    active.value = true;
  },
  onBlur() {
    active.value = false;
    hasSel.value = false;
  },
  onSelectionUpdate({ editor: ed }) {
    hasSel.value = !ed.state.selection.empty;
  },
  onUpdate({ editor }) {
    if (!editor || suppress) return;
    const mdStore = (editor as unknown as {
      storage?: { markdown?: { getMarkdown?: () => string } };
      getMarkdown?: () => string;
    });
    const mdStore2 = mdStore.storage?.markdown;
    const md = mdStore2?.getMarkdown
      ? mdStore2.getMarkdown()
      : mdStore.getMarkdown
        ? mdStore.getMarkdown()
        : editor.getText();
    pushEdit(props.item.id, "body_md", md, props.item.revision);
  },
});

// Rechargement après Ctrl+S / import — jamais pendant l'édition, et sans
// empiler d'édition fantôme (le contenu vient du serveur).
watch(
  () => props.item.body_md,
  (v) => {
    const ed = editor.value;
    if (ed && v !== undefined && !ed.isFocused) {
      suppress = true;
      ed.commands.setContent(v);
      suppress = false;
    }
  },
);

/** Pastille STATUT colorée comme dans le PDF exporté. */
const statusClass = computed(() => {
  const map: Record<string, string> = {
    approved: "st-ok",
    verified: "st-ok",
    implemented: "st-ok",
    in_review: "st-rev",
    working: "st-rev",
    draft: "st-draft",
  };
  return map[props.item.status] ?? "st-draft";
});
</script>

<template>
  <!-- v0.1.6 : pas de cadre lourd — la carte fond dans la page blanche
       (parité WYSIWYG avec le PDF), sélection marquée par la barre gauche.
       v0.1.7 : teintes de diff (cmp-added / cmp-removed / cmp-changed). -->
  <article
    class="card my-4 cursor-pointer border-l-2 border-transparent py-2 pl-3 pr-1"
    :class="[isSelected ? 'border-accent selected' : '', cmp ? 'cmp-' + cmp.state : '']"
    @click="select"
  >
    <!-- v0.1.6 : UNE SEULE ligne d'en-tête — UID composé (monospace, comme
         le PDF) + type + titre éditable, puis à droite Rév. et STATUT. -->
    <div class="flex items-center gap-2">
      <span class="card-uid shrink-0 rounded bg-canvas px-1.5 py-0.5 font-mono text-[11px] text-ink-soft">{{ uidOf(item.id) }}</span>
      <span class="shrink-0 text-[10px] uppercase tracking-wide text-ink-soft">{{ item.kind }}</span>
      <input
        aria-label="Titre de l'élément"
        class="item-title min-w-0 flex-1 bg-transparent font-semibold outline-none"
        :value="item.title"
        :readonly="item.readonly || !!cmp"
        @change="(e) => { const v = (e.target as HTMLInputElement).value; applyLocal(item.id, 'title', v); pushEdit(item.id, 'title', v, item.revision); }"
        @click.stop
      />
      <span class="ordtools shrink-0 gap-1">
        <button class="h-6 w-6 rounded text-ink-soft hover:bg-accent-soft" title="Monter" @click.stop="moveItem(item.id, -1)">↑</button>
        <button class="h-6 w-6 rounded text-ink-soft hover:bg-accent-soft" title="Descendre" @click.stop="moveItem(item.id, 1)">↓</button>
      </span>
      <span class="ml-auto flex shrink-0 items-center gap-1">
        <span class="pill-rev rounded bg-canvas px-1.5 py-0.5 text-[10px] text-ink-soft">Rév. {{ item.revision }}</span>
        <span class="pill-status rounded px-1.5 py-0.5 text-[10px] font-semibold uppercase" :class="statusClass">{{ item.status }}</span>
        <span v-if="item.readonly" class="rounded bg-warn/10 px-1.5 py-0.5 text-[10px] text-warn">CSV</span>
      </span>
    </div>
    <!-- v0.1.7 : mode Comparaison — badges de champs changés (avant → après)
         et diff mot-à-mot inline (ajouts verts soulignés, suppressions
         rouges barrées), au lieu de l'éditeur TipTap. -->
    <template v-if="cmp">
      <div v-if="cmp.fields?.length" class="cmdbadges mt-1 flex flex-wrap gap-1">
        <span v-for="f in cmp.fields ?? []" :key="f.field" class="cmdbadge rounded bg-canvas px-1.5 py-0.5 text-[10px] text-ink-soft">
          {{ f.label }} : {{ f.from || "∅" }} → {{ f.to || "∅" }}
        </span>
      </div>
      <p class="diffbody mt-1 whitespace-pre-wrap text-sm" :class="{ 'cmp-strike': cmp.state === 'removed' }">
        <template v-if="cmp.segments?.length">
          <span v-for="(s, i) in cmp.segments ?? []" :key="i" :class="'seg-' + s.op">{{ s.text }}</span>
        </template>
        <template v-else>{{ item.body_md }}</template>
      </p>
    </template>
    <template v-else>
      <!-- BubbleMenu façon Oxynote : outils flottants sur sélection, réellement
           branchés sur editor.chain().focus()...run(). -->
      <div
        v-if="editor && active && hasSel && !item.readonly"
        class="bubblemenu flex gap-1 rounded border border-line bg-surface px-2 py-1 shadow-lg"
      >
        <button class="h-6 w-7 rounded text-xs font-bold hover:bg-accent-soft" title="Gras" @click="editor.chain().focus().toggleBold().run()">B</button>
        <button class="h-6 w-7 rounded text-xs italic hover:bg-accent-soft" title="Italique" @click="editor.chain().focus().toggleItalic().run()">I</button>
        <button class="h-6 w-7 rounded text-xs hover:bg-accent-soft" title="Titre" @click="editor.chain().focus().toggleHeading({ level: 2 }).run()">H2</button>
        <button class="h-6 w-7 rounded text-xs hover:bg-accent-soft" title="Liste" @click="editor.chain().focus().toggleBulletList().run()">•—</button>
        <button class="h-6 w-7 rounded text-xs hover:bg-accent-soft" title="Tableau" @click="editor.chain().focus().insertTable({ rows: 3, cols: 3, withHeaderRow: true }).run()">▦</button>
      </div>
      <editor-content v-if="editor" :editor="editor" class="prose-sm tiptap-body" />
      <!-- Rationale : réaffiché sous le statement, éditable via PENDING. -->
      <label v-if="!item.readonly" :for="'rationale-' + item.id" class="mt-2 block border-t border-line pt-2 text-[10px] font-semibold uppercase tracking-wide text-ink-soft">Rationale</label>
      <textarea
        v-if="!item.readonly"
        :id="'rationale-' + item.id"
        class="rationale mt-1 min-h-[2.2rem] w-full resize-y rounded border border-line bg-canvas px-2 py-1 text-xs outline-none focus:border-accent"
        placeholder="Justification…"
        :value="rationale"
        @change="onRationale"
        @click.stop
      />
      <p v-else-if="rationale" class="mt-2 border-t border-line pt-2 text-xs text-ink-soft">{{ rationale }}</p>
    </template>
  </article>
</template>

<style scoped>
.ordtools {
  display: none;
}
.card:hover .ordtools,
.card.selected .ordtools {
  display: inline-flex;
}
/* Pastilles STATUT — mêmes familles de couleurs que l'export PDF. */
.st-ok {
  background: #dcfce7;
  color: #166534;
}
.st-rev {
  background: #fef3c7;
  color: #92400e;
}
.st-draft {
  background: #e2e8f0;
  color: #475569;
}
/* v0.1.7 — teintes de diff inline (façon Oxynote / redline). */
.cmp-added {
  background: #f0fdf4;
  border-left-color: #22c55e;
}
.cmp-removed {
  background: #fef2f2;
  border-left-color: #ef4444;
}
.cmp-removed .diffbody,
.cmp-removed .item-title {
  text-decoration: line-through;
}
.cmp-changed {
  background: #fffbeb;
  border-left-color: #f59e0b;
}
.seg-insert {
  background: #dcfce7;
  color: #166534;
  text-decoration: underline;
}
.seg-delete {
  background: #fee2e2;
  color: #991b1b;
  text-decoration: line-through;
}
.cmp-strike {
  text-decoration: line-through;
}
</style>
