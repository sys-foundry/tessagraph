<script setup lang="ts">
import { admin } from "./settings";
import { humanise } from "../labels";

/** Same values as `style.css`. */
const COLOURS: Record<string, string> = { blue: "#2743b0", green: "#2c6e5c", plum: "#7a2e6d", slate: "#3a4358" };
</script>

<template>
  <div class="flex max-w-md flex-col gap-6">
    <label class="text-sm font-medium">Project name <input v-model="admin.draft!.name" class="setname field mt-1.5 font-normal" /></label>
    <fieldset>
      <legend class="text-sm font-medium">Main colour</legend>
      <div class="mt-2 flex gap-3">
        <label v-for="c in admin.info?.accents ?? []" :key="c" class="cursor-pointer rounded-lg border-2 p-0.5 has-[:focus-visible]:outline-2" :class="admin.draft!.accent === c ? 'border-ink' : 'border-transparent'" :title="humanise(c)">
          <input v-model="admin.draft!.accent" type="radio" name="accent" :value="c" class="sr-only" :aria-label="humanise(c)" />
          <span class="block h-10 w-10 rounded-md" :style="{ background: COLOURS[c] }" />
        </label>
      </div>
    </fieldset>
    <div class="flex items-center gap-4 rounded-md border border-line bg-surface p-4 text-sm">
      <span class="mr-auto text-ink-soft">Preview</span>
      <span class="font-medium" :style="{ color: COLOURS[admin.draft!.accent] }">A link</span>
      <span class="rounded-md px-4 py-2 font-medium text-white" :style="{ background: COLOURS[admin.draft!.accent] }">A button</span>
    </div>
  </div>
</template>
