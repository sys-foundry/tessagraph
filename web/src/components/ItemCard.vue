<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { can, store, editField, pushAttr, moveItem, uidOf, type CmpInfo, trashItem, copyItem } from "../store";
import { useEditor, EditorContent, type Editor } from "@tiptap/vue-3";
import StarterKit from "@tiptap/starter-kit";
import { Markdown } from "@tiptap/markdown";
import { TableKit } from "@tiptap/extension-table";
import { humanise, kindLabel } from "../labels";
import Icon from "./Icon.vue";
import TypeIcon from "./TypeIcon.vue";
import { sameStatement, savedMarkdown } from "../markdown";
import type { ItemDto } from "../api";

const props = defineProps<{
  item: ItemDto & { body_md?: string };
  side?: "main" | "second" | undefined;
  /** v0.1.7 — diff state (inline compare mode): added | removed |
   * changed (badges + word-by-word segments). Absent = normal editing. */
  cmp?: CmpInfo | undefined;
  /** The card shows a past state: nothing in it can be edited. */
  locked?: boolean | undefined;
}>();

/** Rows of a table and past states are read, not edited. */
const readonly = computed(() => !!props.item.readonly || !!props.locked || !can("author"));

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
    if (!readonly.value) pushAttr(props.item.id, { rationale: v });
  },
});

/** An empty rationale only takes room on the item one works on. */
const showRationale = computed(() => !readonly.value && (isSelected.value || rationale.value !== ""));

function onRationale(ev: Event): void {
  rationale.value = (ev.target as HTMLTextAreaElement).value;
}

let suppress = false;

/** v0.1.20 — trash: confirmation before a reversible removal. */
function trashConfirm(id: string): void {
  if (window.confirm(`Move ${id} to trash? (it can be restored)`)) void trashItem(id);
}

/** Contextual tool menu: visible only with an active editor + selection. */
const active = ref(false);
const hasSel = ref(false);

/** Excel/Word paste: <table> elements are KEPT (WYSIWYG) — only the
 * office HTML outside tables is flattened to text. */
function cleanPaste(html: string): string {
  if (/<table[\s>]/i.test(html)) return html;
  const doc = new DOMParser().parseFromString(html, "text/html");
  return doc.body.textContent ?? "";
}

/** The statement is Markdown on both sides: read as such, saved as such. */
const markdown = (ed: Editor): string => savedMarkdown(ed.getMarkdown());

/** The rich editor would lose a part of this statement: its Markdown is shown
 * instead. Decided when a text arrives, never while it is being typed. */
const asSource = ref(false);
let typed: string | undefined;

function checkSource(ed: Editor, source: string): void {
  asSource.value = !sameStatement(source, markdown(ed));
}

function onSource(ev: Event): void {
  typed = (ev.target as HTMLTextAreaElement).value;
  editField(props.item.id, "body_md", typed);
}

const editor = useEditor({
  extensions: [StarterKit, Markdown, ...(TableKit ? [TableKit] : [])],
  content: props.item.body_md ?? "",
  contentType: "markdown",
  editable: !readonly.value,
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
  onUpdate({ editor: ed }) {
    if (!suppress && !readonly.value) editField(props.item.id, "body_md", markdown(ed as Editor));
  },
});

// After the hook of `useEditor`, which creates the editor.
onMounted(() => {
  if (editor.value) checkSource(editor.value as Editor, props.item.body_md ?? "");
});

watch(readonly, (locked) => editor.value?.setEditable(!locked, false));

// The statement changed elsewhere: other panel, grid, cancelled edit, save.
// What is being typed here is already the current value, up to the blanks
// that the server trims, and is left alone.
watch(
  () => props.item.body_md,
  (v) => {
    const ed = editor.value;
    if (!ed || v === undefined || (asSource.value && v.trim() === typed?.trim())) return;
    if (markdown(ed).trim() === v.trim()) {
      asSource.value = false;
      return;
    }
    suppress = true;
    ed.commands.setContent(v, { contentType: "markdown", emitUpdate: false });
    suppress = false;
    checkSource(ed, v);
  },
);

/** STATUS pill coloured like the exported PDF. */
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
  <!-- v0.1.6: no heavy frame — the card melts into the white page
       (WYSIWYG parity with the PDF), selection marked by the left bar.
       v0.1.7: diff tints (cmp-added / cmp-removed / cmp-changed). -->
  <article
    class="card -mx-4 my-2 rounded-md px-4 py-2"
    :data-item="item.id"
    :class="[isSelected ? 'selected bg-canvas' : '', cmp ? 'cmp-' + cmp.state : '']"
    @click="select"
  >
    <!-- Number, type and status in small; the title is what one reads. -->
    <div class="flex h-6 items-center gap-2 text-xs text-ink-soft">
      <span class="card-uid shrink-0">{{ uidOf(item.id) }}</span>
      <span class="flex shrink-0 items-center gap-1"><TypeIcon :kind="item.kind" :size="15" /> {{ kindLabel(item.kind) }}</span>
      <span class="pill-status shrink-0 rounded px-1.5 py-0.5 text-[11px] font-medium" :class="statusClass" :title="'Revision ' + item.revision">{{ humanise(item.status) }}</span>
      <span v-if="item.readonly" class="shrink-0 rounded bg-warn/10 px-1.5 py-0.5 text-[11px] text-warn" title="Comes from a table file: edit the file">Read-only</span>
      <span v-if="!locked && !cmp" class="ordtools ml-auto shrink-0 gap-1">
        <button v-if="!readonly" class="flex h-6 w-6 items-center justify-center rounded hover:bg-accent-soft" title="Move up" aria-label="Move up" @click.stop="moveItem(item.id, -1)"><Icon name="up" :size="15" /></button>
        <button v-if="!readonly" class="flex h-6 w-6 items-center justify-center rounded hover:bg-accent-soft" title="Move down" aria-label="Move down" @click.stop="moveItem(item.id, 1)"><Icon name="downward" :size="15" /></button>
        <button class="rounded px-1.5 hover:bg-accent-soft" title="Copy, then paste it from the Item menu" @click.stop="copyItem(item.id)">Copy</button>
        <button v-if="!readonly" class="flex h-6 w-6 items-center justify-center rounded hover:bg-accent-soft hover:text-warn" title="Move to the trash" aria-label="Move to the trash" @click.stop="trashConfirm(item.id)"><Icon name="trash" :size="15" /></button>
      </span>
    </div>
    <input
      aria-label="Item title"
      class="item-title w-full bg-transparent text-[17px] font-semibold outline-none"
      :value="item.title"
      :readonly="readonly || !!cmp"
      @input="editField(item.id, 'title', ($event.target as HTMLInputElement).value)"
      @focus="select"
      @click.stop
    />
    <!-- v0.1.7: Compare mode — changed-field badges (before -> after)
         and inline word-by-word diff (green underlined additions, red
         struck-through removals), instead of the TipTap editor. -->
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
      <!-- BubbleMenu Oxynote-style: floating tools on selection, actually
           wired to editor.chain().focus()...run(). -->
      <div
        v-if="editor && active && hasSel && !readonly && !asSource"
        class="bubblemenu flex gap-1 rounded border border-line bg-surface px-2 py-1 shadow-lg"
      >
        <button class="h-6 w-7 rounded text-xs font-bold hover:bg-accent-soft" title="Bold" @click="editor.chain().focus().toggleBold().run()">B</button>
        <button class="h-6 w-7 rounded text-xs italic hover:bg-accent-soft" title="Italic" @click="editor.chain().focus().toggleItalic().run()">I</button>
        <button class="h-6 w-7 rounded text-xs hover:bg-accent-soft" title="Heading" @click="editor.chain().focus().toggleHeading({ level: 2 }).run()">H2</button>
        <button class="h-6 w-7 rounded text-xs hover:bg-accent-soft" title="List" aria-label="List" @click="editor.chain().focus().toggleBulletList().run()"><Icon name="list" :size="15" class="mx-auto" /></button>
        <button class="h-6 w-7 rounded text-xs hover:bg-accent-soft" title="Table" aria-label="Table" @click="editor.chain().focus().insertTable({ rows: 3, cols: 3, withHeaderRow: true }).run()"><Icon name="table" :size="15" class="mx-auto" /></button>
      </div>
      <!-- The rich editor does not know a part of this text: Markdown as is. -->
      <template v-if="asSource">
        <p class="source-note mt-1 text-xs text-ink-soft">Shown as Markdown: the rich editor cannot keep all of this text.</p>
        <textarea
          class="source mt-1 w-full resize-y rounded border border-line bg-canvas px-2 py-1 font-mono text-xs outline-none focus:border-accent"
          aria-label="Statement in Markdown"
          :rows="Math.min(24, (item.body_md ?? '').split('\n').length + 1)"
          :value="item.body_md"
          :readonly="readonly"
          @input="onSource"
          @click.stop
        />
      </template>
      <editor-content v-else-if="editor" :editor="editor" class="prose-sm tiptap-body" />
      <!-- Rationale: shown again under the statement, editable via PENDING. -->
      <label v-if="showRationale" :for="'rationale-' + item.id" class="mt-2 block text-xs font-semibold text-ink-soft">Rationale</label>
      <textarea
        v-if="showRationale"
        :id="'rationale-' + item.id"
        class="rationale mt-1 min-h-[2.2rem] w-full resize-y rounded border border-line bg-canvas px-2 py-1 text-xs outline-none focus:border-accent"
        placeholder="Why this item…"
        :value="rationale"
        @input="onRationale"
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
/* STATUS pills — same colour families as the PDF export. */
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
/* v0.1.7 — inline diff tints (Oxynote / redline style). */
.cmp-added {
  background: #f0fdf4;
  border-left: 3px solid #22c55e;
}
.cmp-removed {
  background: #fef2f2;
  border-left: 3px solid #ef4444;
}
.cmp-removed .diffbody,
.cmp-removed .item-title {
  text-decoration: line-through;
}
.cmp-changed {
  background: #fffbeb;
  border-left: 3px solid #f59e0b;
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
