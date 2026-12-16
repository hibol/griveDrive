<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import type { JobOverview } from "../types";

const props = defineProps<{ job: JobOverview }>();
defineEmits<{ backupNow: [] }>();

const { t, locale } = useI18n();

function formatDate(value: string | null): string {
  if (!value) return "";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  return date.toLocaleString(locale.value, { dateStyle: "medium", timeStyle: "short" });
}

const lastRun = computed(
  () => formatDate(props.job.last_result?.finished_at ?? props.job.finished_at) || t("job.never"),
);
const nextRun = computed(() => formatDate(props.job.next_run) || t("job.unknown"));

const isRunning = computed(() => props.job.state === "running");
// Only a measured total gives a real percentage; rclone may not know it yet.
const percent = computed(() => {
  const progress = props.job.progress;
  if (!progress || progress.total_bytes <= 0) return null;
  return Math.min(100, Math.round((progress.bytes / progress.total_bytes) * 100));
});
const filesText = computed(() => {
  const progress = props.job.progress;
  if (!progress) return "";
  return progress.total_files > 0
    ? t("job.files", { done: progress.files, total: progress.total_files })
    : t("job.filesDone", { done: progress.files });
});
</script>

<template>
  <article class="job" :class="`state-${job.state}`">
    <header>
      <h2>{{ job.name }}</h2>
      <span class="badge">{{ t(`state.${job.state}`) }}</span>
    </header>

    <div v-if="isRunning" class="progress">
      <progress v-if="percent !== null" max="100" :value="percent"></progress>
      <progress v-else></progress>
      <span>{{ filesText }}</span>
    </div>

    <p v-if="job.last_error && job.state === 'error'" class="detail error">
      {{ t(`errors.${job.last_error.kind}`) }}
    </p>

    <dl>
      <dt>{{ t("job.lastRun") }}</dt>
      <dd>{{ lastRun }}</dd>
      <dt>{{ t("job.nextRun") }}</dt>
      <dd>{{ nextRun }}</dd>
    </dl>

    <button type="button" :disabled="isRunning" @click="$emit('backupNow')">
      {{ t("job.backupNow") }}
    </button>
  </article>
</template>
