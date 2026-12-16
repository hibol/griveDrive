<script setup lang="ts">
import { onMounted, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { describeError, listSourceDirs } from "../api";
import { child, toggle } from "../exclusions";
import type { Exclude, SourceDir } from "../types";
import ExclusionNode from "./ExclusionNode.vue";
import { resetSizes } from "./sizeQueue";

// The tree edits `exclude.paths` of the job being edited, in place.
const props = defineProps<{ source: string; exclude: Exclude }>();

const { t } = useI18n();
const roots = ref<SourceDir[] | null>(null);
const error = ref<string | null>(null);

async function load() {
  roots.value = null;
  error.value = null;
  resetSizes();
  if (!props.source) return;
  try {
    roots.value = await listSourceDirs(props.source, "", props.exclude);
  } catch (e) {
    error.value = describeError(e).message;
    roots.value = [];
  }
}

function onToggle(path: string) {
  props.exclude.paths = toggle(props.exclude.paths, path);
}

onMounted(load);
// A new source means a new tree. (Edits of the exclusions must not reload it.)
watch(() => props.source, load);
</script>

<template>
  <div class="tree-box">
    <p v-if="!source" class="muted">{{ t("tree.chooseSource") }}</p>
    <p v-else-if="error" class="error">{{ error }}</p>
    <p v-else-if="roots === null" class="muted">{{ t("browser.loading") }}</p>
    <ul v-else class="tree root">
      <ExclusionNode
        v-for="dir in roots"
        :key="dir.name"
        :source="source"
        :path="child('', dir.name)"
        :name="dir.name"
        :auto-excluded="dir.auto_excluded"
        :exclude="exclude"
        @toggle="onToggle"
      />
      <li v-if="roots.length === 0" class="muted">{{ t("tree.noSubfolders") }}</li>
    </ul>
    <p class="hint">{{ t("tree.hint") }}</p>
  </div>
</template>
