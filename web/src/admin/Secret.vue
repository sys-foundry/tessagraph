<script setup lang="ts">
import { ref } from "vue";

/** What the server shows once: to copy now, and to hand over. */
defineProps<{ value: string; label: string }>();
const emit = defineEmits<{ close: [] }>();
const field = ref<HTMLInputElement | null>(null);
const copied = ref(false);

async function copy(): Promise<void> {
  field.value?.select();
  // Without HTTPS the browser gives no clipboard: the text is selected.
  copied.value = await (navigator.clipboard?.writeText(field.value?.value ?? "") ?? Promise.reject(new Error("no clipboard"))).then(() => true, () => false);
}
</script>

<template>
  <div class="secret flex flex-col gap-2 rounded-md border border-accent bg-accent-soft p-4 text-sm" role="status">
    <p><strong>{{ label }}</strong> <slot /></p>
    <div class="flex gap-2">
      <input ref="field" readonly class="secretvalue field min-w-0 font-mono text-xs" :aria-label="label" :value="value" @focus="field?.select()" />
      <button class="copysecret btn" @click="copy">{{ copied ? "Copied" : "Copy" }}</button>
      <button class="closesecret btn" @click="emit('close')">Done</button>
    </div>
  </div>
</template>
