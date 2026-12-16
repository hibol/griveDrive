<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import type { Job } from "../types";
import ExclusionTree from "./ExclusionTree.vue";

const props = defineProps<{ job: Job }>();
const { t } = useI18n();

// One pattern per line in the text box; empty lines are dropped.
const patterns = computed({
  get: () => props.job.exclude.global_patterns.join("\n"),
  set: (text: string) => {
    props.job.exclude.global_patterns = text
      .split("\n")
      .map((line) => line.trim())
      .filter((line) => line !== "");
  },
});
</script>

<template>
  <div class="fields">
    <ExclusionTree :source="job.source" :exclude="job.exclude" />

    <label class="stack">
      {{ t("exclusions.patterns") }}
      <textarea v-model="patterns" rows="4" spellcheck="false"></textarea>
    </label>
    <p class="hint">{{ t("exclusions.patternsHint") }}</p>

    <label class="check">
      <input v-model="job.exclude.exclude_caches" type="checkbox" />
      {{ t("exclusions.caches") }}
    </label>
    <p class="hint">{{ t("exclusions.marker", { file: job.exclude.marker_file }) }}</p>
  </div>
</template>
