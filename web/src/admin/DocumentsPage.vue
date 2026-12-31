<script setup lang="ts">
import { computed, ref } from "vue";
import { api, type Branding } from "../api";
import { store } from "../store";
import { kindLabel } from "../labels";
import { admin, changes } from "./settings";

const docs = computed(() => store.boot?.docs ?? []);
const branding = computed(() => admin.draft!.schema.branding);
const templateLabel = (t: string): string => admin.doctypes.types.find((x) => x.template === t)?.label ?? t;
/** `templates/` also holds files that are not made for documents. */
const templates = computed(() => [...new Set([...admin.doctypes.types.map((t) => t.template), ...Object.values(admin.former!.templates)])].filter((t) => t && t !== "traceability"));

const ZONES: { key: keyof Branding; label: string }[] = [
  { key: "header_left", label: "Header, left" },
  { key: "header_center", label: "Header, centre" },
  { key: "header_right", label: "Header, right" },
  { key: "footer_left", label: "Footer, left" },
  { key: "footer_center", label: "Footer, centre" },
  { key: "footer_right", label: "Footer, right" },
];
const sample = ref(docs.value[0]?.id ?? "");
</script>

<template>
  <div class="flex flex-col gap-8">
    <div class="overflow-x-auto rounded-md border border-line bg-surface">
      <table class="doctable w-full text-left text-sm">
        <thead><tr class="border-b border-line text-xs text-ink-soft"><th class="px-4 py-3 font-semibold">Document</th><th class="px-4 py-3 font-semibold">Holds</th><th class="px-4 py-3 font-semibold">PDF template</th></tr></thead>
        <tbody>
          <tr v-for="d in docs" :key="d.id" class="border-b border-line last:border-0">
            <td class="px-4 py-2 font-medium">{{ d.title }}</td>
            <td class="px-4 py-2">{{ d.synthetic ? "Made from the other documents" : (d.kinds ?? []).map(kindLabel).join(", ") }}</td>
            <td class="px-4 py-2">
              <span v-if="d.synthetic">Traceability matrix</span>
              <select v-else v-model="admin.draft!.templates[d.id]" class="doctemplate field h-8 w-auto" :aria-label="'PDF template of ' + d.title"><option v-for="t in templates" :key="t" :value="t">{{ templateLabel(t) }}</option></select>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <section class="flex flex-col gap-4">
      <div>
        <h2 class="text-lg font-semibold">On every page of the PDF</h2>
        <p class="mt-1 text-sm text-ink-soft">These words are replaced: <code>{key}</code> code of the project, <code>{doc}</code> document, <code>{title}</code> its title, <code>{page}</code> and <code>{pages}</code>.</p>
      </div>
      <div class="grid gap-3 text-sm sm:grid-cols-3">
        <label v-for="z in ZONES" :key="z.key">{{ z.label }} <input v-model="branding[z.key]" class="field mt-1" :class="'zone-' + z.key" /></label>
      </div>
      <div class="flex flex-wrap items-end gap-4 text-sm">
        <label>Paper <select v-model="branding.paper" class="field mt-1 w-28"><option value="a4">A4</option><option value="a3">A3</option><option value="us-letter">US Letter</option></select></label>
        <label>Colour of the titles <input v-model="branding.accent" type="color" class="mt-1 block h-9 w-16 cursor-pointer rounded-md border border-line bg-surface p-1" /></label>
        <label>Words on a draft <input v-model="branding.draft_banner" class="field mt-1 w-44" /></label>
      </div>
      <div class="flex flex-wrap items-center gap-3 text-sm">
        <select v-model="sample" class="field w-auto" aria-label="Document to preview"><option v-for="d in docs" :key="d.id" :value="d.id">{{ d.title }}</option></select>
        <a class="btn" :href="api.exportPreviewUrl(sample)" target="_blank">See its PDF</a>
        <span v-if="changes.length" class="text-ink-soft">The PDF shows the settings already applied.</span>
      </div>
    </section>
  </div>
</template>
