<script setup lang="ts">
// One folder level at a time: click a folder to go in, "Up" to go out, then
// "Use this folder". Works for local folders and for Drive folders: only the
// `load` function differs (docs: no native dialog, so no extra dependency).
import { onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { describeError } from "../api";

const props = defineProps<{
  /** Where to start when `modelValue` is empty. */
  root: string;
  /** Shown before the path (`Drive:`), purely cosmetic. */
  label: string;
  modelValue: string;
  load: (path: string) => Promise<string[]>;
}>();
const emit = defineEmits<{ "update:modelValue": [path: string]; close: [] }>();

const { t } = useI18n();
const current = ref(props.modelValue || props.root);
const names = ref<string[]>([]);
const loading = ref(false);
const error = ref<string | null>(null);

function parentOf(path: string): string {
  const slash = path.lastIndexOf("/");
  if (slash < 0) return "";
  return slash === 0 ? "/" : path.slice(0, slash);
}
function join(base: string, name: string): string {
  if (base === "") return name;
  return base === "/" ? `/${name}` : `${base}/${name}`;
}
const atTop = () => current.value === "" || current.value === "/";

// Each load gets a number: if the person navigates again before an answer comes
// back, the old answer is dropped (a slow Drive can answer out of order).
let lastLoad = 0;
async function refresh() {
  const mine = ++lastLoad;
  loading.value = true;
  error.value = null;
  // Never keep showing the previous folder's list under the new path: a click on
  // it would be joined to the wrong folder (Drive:A/A/A).
  names.value = [];
  try {
    const found = await props.load(current.value);
    if (mine === lastLoad) names.value = found;
  } catch (e) {
    if (mine !== lastLoad) return;
    const problem = describeError(e);
    error.value = problem.kind === "token_expired" ? t("errors.token_expired") : problem.message;
  } finally {
    if (mine === lastLoad) loading.value = false;
  }
}
function enter(name: string) {
  if (loading.value) return;
  current.value = join(current.value, name);
  void refresh();
}
function up() {
  if (loading.value) return;
  current.value = parentOf(current.value);
  void refresh();
}
function choose() {
  emit("update:modelValue", current.value);
  emit("close");
}
onMounted(refresh);
</script>

<template>
  <div class="browser">
    <div class="browser-bar">
      <button type="button" :disabled="atTop() || loading" @click="up">↑ {{ t("browser.up") }}</button>
      <code class="browser-path">{{ label }}{{ current || "/" }}</code>
    </div>
    <p v-if="error" class="error">{{ error }}</p>
    <ul class="browser-list">
      <li v-for="name in names" :key="name">
        <button type="button" class="link" @click="enter(name)">📁 {{ name }}</button>
      </li>
      <li v-if="!loading && !error && names.length === 0" class="muted">{{ t("browser.empty") }}</li>
      <li v-if="loading" class="muted">{{ t("browser.loading") }}</li>
    </ul>
    <div class="browser-actions">
      <button type="button" class="primary" @click="choose">{{ t("browser.use") }}</button>
      <button type="button" @click="emit('close')">{{ t("common.cancel") }}</button>
    </div>
  </div>
</template>
