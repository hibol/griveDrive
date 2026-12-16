<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import { formatBytes, formatDate } from "../format";
import type { JobOverview } from "../types";

const props = defineProps<{ job: JobOverview }>();
defineEmits<{
  backupNow: [];
  edit: [];
  togglePause: [];
  journal: [];
  reconnect: [];
}>();

const { t, locale } = useI18n();

const lastRun = computed(
  () =>
    formatDate(props.job.last_result?.finished_at ?? props.job.finished_at, locale.value) ||
    t("job.never"),
);
const nextRun = computed(() => formatDate(props.job.next_run, locale.value) || t("job.unknown"));
const isRunning = computed(() => props.job.state === "running");
// Only a measured total gives a real percentage; rclone may not know it yet.
const percent = computed(() => {
  const progress = props.job.progress;
  if (!progress || progress.total_bytes <= 0) return null;
  return Math.min(100, Math.round((progress.bytes / progress.total_bytes) * 100));
});
const progressText = computed(() => {
  const progress = props.job.progress;
  if (!progress) return "";
  const files =
    progress.total_files > 0
      ? t("job.files", { done: progress.files, total: progress.total_files })
      : t("job.filesDone", { done: progress.files });
  const speed = progress.speed_bps > 0 ? ` · ${formatBytes(progress.speed_bps, locale.value)}/s` : "";
  return files + speed;
});
</script>

<template>
  <article class="job card" :class="`state-${job.state}`">
    <header>
      <h2>{{ job.name }}</h2>
      <span class="badge">{{ t(`state.${job.state}`) }}</span>
    </header>

    <div v-if="isRunning" class="progress">
      <progress v-if="percent !== null" max="100" :value="percent"></progress>
      <progress v-else></progress>
      <span>{{ progressText }}</span>
    </div>

    <p v-if="job.last_error && job.state === 'error'" class="detail error">
      {{ t(`errors.${job.last_error.kind}`) }}
      <button v-if="job.last_error.kind === 'token_expired'" type="button" class="link" @click="$emit('reconnect')">
        {{ t("job.reconnect") }}
      </button>
    </p>

    <dl>
      <dt>{{ t("job.lastRun") }}</dt>
      <dd>{{ lastRun }}</dd>
      <dt>{{ t("job.nextRun") }}</dt>
      <dd>{{ job.paused || !job.enabled ? t("job.pausedNext") : nextRun }}</dd>
    </dl>

    <div class="actions">
      <button type="button" class="primary" :disabled="isRunning" @click="$emit('backupNow')">
        {{ t("job.backupNow") }}
      </button>
      <button type="button" @click="$emit('togglePause')">
        {{ job.paused ? t("job.resume") : t("job.pause") }}
      </button>
      <button type="button" @click="$emit('edit')">{{ t("job.edit") }}</button>
      <button type="button" @click="$emit('journal')">{{ t("job.journal") }}</button>
    </div>
  </article>
</template>
