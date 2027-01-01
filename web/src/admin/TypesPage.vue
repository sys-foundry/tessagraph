<script setup lang="ts">
import { computed, reactive, ref } from "vue";
import type { AttrDef, ItemType } from "../api";
import { count } from "../labels";
import { admin, idFrom, newAttr } from "./settings";
import Icon from "../components/Icon.vue";
import TypeIcon from "../components/TypeIcon.vue";
import IconPicker from "./IconPicker.vue";

const types = computed(() => admin.draft?.schema.types ?? []);
const isNew = (t: ItemType): boolean => !admin.former?.schema.types.some((x) => x.id === t.id);
const isNewAttr = (t: ItemType, a: AttrDef): boolean => !admin.former?.schema.types.find((x) => x.id === t.id)?.attrs.some((x) => x.id === a.id);
const open = ref("");
/** Type whose icon is being chosen. */
const drawingOf = ref("");
/** Its button, where the keyboard goes back: only one type is open at a time. */
const chooser = ref<HTMLButtonElement[]>([]);
function chosen(): void {
  drawingOf.value = "";
  chooser.value[0]?.focus();
}

const KINDS: { id: AttrDef["type"]; label: string }[] = [
  { id: "text", label: "Text" },
  { id: "long_text", label: "Long text" },
  { id: "number", label: "Number" },
  { id: "bool", label: "Yes / no" },
  { id: "date", label: "Date" },
  { id: "enum", label: "List of choices" },
];
const kindOf = (a: AttrDef): string => KINDS.find((k) => k.id === a.type)?.label ?? "Reference";

const field = reactive({ label: "", type: "text" as AttrDef["type"], options: "", why: "" });
function addField(t: ItemType): void {
  const label = field.label.trim();
  const options = field.type === "enum" ? field.options.split(",").map((o) => o.trim()).filter(Boolean) : [];
  field.why = !label ? "Give the field a name." : field.type === "enum" && !options.length ? "Give the choices, separated by commas." : "";
  if (field.why) return;
  t.attrs.push(newAttr(label, field.type, options, t.attrs.map((a) => a.id)));
  Object.assign(field, { label: "", type: "text", options: "" });
}

const type = reactive({ label: "", prefix: "", why: "" });
function addType(): void {
  const label = type.label.trim();
  const prefix = type.prefix.trim().toUpperCase();
  const taken = types.value.find((t) => t.prefix.toUpperCase() === prefix);
  type.why = !label ? "Give the type a name." : !/^[A-Z][A-Z0-9]{0,7}$/.test(prefix) ? "The prefix is made of 1 to 8 letters or digits, and starts with a letter." : taken ? `“${taken.label}” already uses this prefix.` : "";
  if (type.why) return;
  const id = idFrom(label, types.value.map((t) => t.id));
  types.value.push({ id, label, plural: "", prefix, color: "", icon: "", attrs: [], card: "" });
  Object.assign(type, { label: "", prefix: "" });
  open.value = id;
}
function drop<T>(list: T[], one: T): void {
  list.splice(list.indexOf(one), 1);
}
</script>

<template>
  <div class="flex flex-col gap-6">
    <div class="divide-y divide-line rounded-md border border-line bg-surface">
      <section v-for="t in types" :key="t.id" class="typerow" :data-type="t.id">
        <button class="flex w-full items-center gap-3 px-4 py-3 text-left hover:bg-canvas" :aria-expanded="open === t.id" @click="open = open === t.id ? '' : t.id">
          <Icon :name="open === t.id ? 'down' : 'right'" :size="16" />
          <TypeIcon :kind="t.id" :icon="t.icon" :size="20" />
          <strong class="w-40 truncate">{{ t.label }}</strong>
          <span class="w-28 text-sm text-ink-soft">{{ t.prefix }}-00001</span>
          <span class="min-w-0 flex-1 truncate text-sm text-ink-soft max-sm:hidden">{{ t.attrs.some((a) => a.required) ? "Required: " + t.attrs.filter((a) => a.required).map((a) => a.label).join(", ") : "Nothing required" }}</span>
          <span class="whitespace-nowrap text-sm text-ink-soft">{{ count(admin.counts[t.id] ?? 0, "item") }}</span>
        </button>
        <div v-if="open === t.id" class="flex flex-col gap-4 bg-canvas px-4 py-4 sm:pl-11">
          <label class="max-w-sm text-sm font-medium">Name <input v-model="t.label" class="typelabel field mt-1 font-normal" /></label>
          <div class="flex items-center gap-3 text-sm"><span class="font-medium">Icon</span> <button ref="chooser" type="button" class="chooseicon btn" :aria-expanded="drawingOf === t.id" @click="drawingOf = drawingOf === t.id ? '' : t.id"><TypeIcon :kind="t.id" :icon="t.icon" :size="20" /> Choose…</button></div>
          <IconPicker v-if="drawingOf === t.id" v-model="t.icon" :kind="t.id" :label="t.label" @close="chosen" />
          <table v-if="t.attrs.length" class="w-full text-left text-sm">
            <thead class="text-xs text-ink-soft"><tr><th class="pb-1 font-semibold">Field</th><th class="pb-1 font-semibold">Kind</th><th class="pb-1 font-semibold">Required</th><th /></tr></thead>
            <tbody>
              <tr v-for="a in t.attrs" :key="a.id">
                <td class="py-1 pr-3"><input v-model="a.label" class="field h-8" :aria-label="'Name of the field ' + a.id" /></td>
                <td class="py-1 pr-3">{{ kindOf(a) }}<span v-if="a.options.length" class="text-ink-soft">: {{ a.options.join(", ") }}</span></td>
                <td class="py-1"><input v-model="a.required" type="checkbox" class="attrrequired h-4 w-4 accent-accent" :aria-label="a.label + ' required'" /></td>
                <td class="py-1 text-right"><button v-if="isNewAttr(t, a)" class="subbtn text-warn" @click="drop(t.attrs, a)">Remove</button></td>
              </tr>
            </tbody>
          </table>
          <form class="flex flex-wrap items-end gap-2 text-sm" @submit.prevent="addField(t)">
            <label>New field <input v-model="field.label" class="fieldlabel field mt-1 w-48" /></label>
            <label>Kind <select v-model="field.type" class="fieldtype field mt-1 w-40"><option v-for="k in KINDS" :key="k.id" :value="k.id">{{ k.label }}</option></select></label>
            <label v-if="field.type === 'enum'">Choices <input v-model="field.options" class="fieldoptions field mt-1 w-56" placeholder="low, medium, high" /></label>
            <button type="submit" class="addfield btn"><Icon name="plus" :size="16" /> Add</button>
            <p v-if="field.why" class="w-full text-warn" role="alert">{{ field.why }}</p>
          </form>
          <button v-if="isNew(t)" class="subbtn self-start text-warn" @click="drop(types, t)">Remove this new type</button>
        </div>
      </section>
    </div>
    <form class="flex flex-wrap items-end gap-2 text-sm" @submit.prevent="addType">
      <label>New type <input v-model="type.label" class="newtypelabel field mt-1 w-56" placeholder="Safety goal" /></label>
      <label>Prefix of its numbers <input v-model="type.prefix" class="newtypeprefix field mt-1 w-40 uppercase" placeholder="SG" /></label>
      <button type="submit" class="addtype btn"><Icon name="plus" :size="16" /> Add the type</button>
      <p v-if="type.why" class="w-full text-warn" role="alert">{{ type.why }}</p>
    </form>
  </div>
</template>
