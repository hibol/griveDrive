<script setup lang="ts">
// One folder of the exclusion tree. Its sub-folders are listed only when it is
// opened, and its size is estimated in the background.
import { computed, onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { describeError, listSourceDirs } from "../api";
import { child, nodeState } from "../exclusions";
import { formatBytes } from "../format";
import type { Exclude, SizeEstimate, SourceDir } from "../types";
import { estimateSize } from "./sizeQueue";

const props = defineProps<{
  source: string;
  /** Path of this folder inside the source, like "/Videos/raw". */
  path: string;
  name: string;
  autoExcluded: SourceDir["auto_excluded"];
  exclude: Exclude;
}>();
const emit = defineEmits<{ toggle: [path: string] }>();

const { t, locale } = useI18n();
const open = ref(false);
const children = ref<SourceDir[] | null>(null);
const error = ref<string | null>(null);
const size = ref<SizeEstimate | null>(null);

const state = computed(() => nodeState(props.exclude.paths, props.path));
const disabled = computed(() => state.value === "inherited" || props.autoExcluded !== null);
const checked = computed(
  () => props.autoExcluded === null && (state.value === "included" || state.value === "partial"),
);

const sizeText = computed(() => {
  if (!size.value) return "…";
  const text = formatBytes(size.value.bytes, locale.value);
  return size.value.complete ? text : `≥ ${text}`;
});

async function toggleOpen() {
  open.value = !open.value;
  if (open.value && children.value === null) {
    try {
      children.value = await listSourceDirs(props.source, props.path, props.exclude);
    } catch (e) {
      error.value = describeError(e).message;
      children.value = [];
    }
  }
}

onMounted(() => {
  // Folders that will not be backed up anyway need no size.
  if (props.autoExcluded === null) {
    estimateSize(props.source, props.path).then(
      (estimate) => (size.value = estimate),
      () => (size.value = null),
    );
  }
});
</script>

<template>
  <li class="node">
    <div class="node-row" :class="{ dim: state === 'excluded' || state === 'inherited' || autoExcluded }">
      <button type="button" class="chevron" :aria-label="open ? t('tree.collapse') : t('tree.expand')" @click="toggleOpen">
        {{ open ? "▾" : "▸" }}
      </button>
      <input
        type="checkbox"
        :checked="checked"
        :indeterminate="state === 'partial'"
        :disabled="disabled"
        @change="emit('toggle', path)"
      />
      <span class="node-name">{{ name }}</span>
      <span v-if="autoExcluded" class="tag">{{ t(`tree.auto.${autoExcluded}`) }}</span>
      <span v-if="autoExcluded === null" class="node-size">{{ sizeText }}</span>
    </div>
    <p v-if="error" class="error">{{ error }}</p>
    <ul v-if="open && children" class="tree">
      <ExclusionNode
        v-for="sub in children"
        :key="sub.name"
        :source="source"
        :path="child(path, sub.name)"
        :name="sub.name"
        :auto-excluded="sub.auto_excluded"
        :exclude="exclude"
        @toggle="emit('toggle', $event)"
      />
      <li v-if="children.length === 0" class="muted node-empty">{{ t("tree.noSubfolders") }}</li>
    </ul>
  </li>
</template>
