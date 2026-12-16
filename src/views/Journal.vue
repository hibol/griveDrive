<script setup lang="ts">
import { computed, onMounted, onBeforeUnmount, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { describeError, listRuns, onSnapshot, runDetail } from "../api";
import { formatDate } from "../format";
import { jobs } from "../store";
import type { RunDetail, RunRecord } from "../types";

const props = defineProps<{ jobId: string | null }>();
const { t, locale } = useI18n();

const filter = ref<string>(props.jobId ?? "");
const runs = ref<RunRecord[]>([]);
const selected = ref<RunDetail | null>(null);
const error = ref<string | null>(null);
const copied = ref(false);

const nameOf = (id: string) => jobs.value.find((job) => job.id === id)?.name ?? id;

async function load() {
  try {
    runs.value = await listRuns(filter.value || null);
  } catch (e) {
    error.value = describeError(e).message;
  }
}

async function open(record: RunRecord) {
  copied.value = false;
  selected.value = await runDetail(record.job_id, record.started_at);
}

async function copyReport() {
  if (!selected.value) return;
  try {
    await navigator.clipboard.writeText(selected.value.report);
    copied.value = true;
  } catch {
    // Some webviews refuse clipboard access: the report stays selectable below.
    copied.value = false;
  }
}

const isRunningNow = computed(() => runs.value.some((r) => r.state === "running"));

watch(filter, () => {
  selected.value = null;
  void load();
});

// A run in progress changes the list: look again when the status changes.
let stop: (() => void) | null = null;
onMounted(async () => {
  await load();
  stop = await onSnapshot(() => void load());
});
onBeforeUnmount(() => stop?.());
</script>

<template>
  <section>
    <div class="title-row">
      <h1>{{ t("journal.title") }}</h1>
      <label>
        {{ t("journal.filter") }}
        <select v-model="filter">
          <option value="">{{ t("journal.allJobs") }}</option>
          <option v-for="job in jobs" :key="job.id" :value="job.id">{{ job.name }}</option>
        </select>
      </label>
    </div>
    <p v-if="error" class="banner error">{{ error }}</p>
    <p v-if="isRunningNow" class="muted">{{ t("journal.runningNow") }}</p>

    <div v-if="runs.length === 0" class="card empty">
      <p>{{ t("journal.empty") }}</p>
    </div>

    <div v-else class="journal">
      <ul class="runs card">
        <li
          v-for="run in runs"
          :key="run.job_id + run.started_at"
          :class="{ active: selected?.record.started_at === run.started_at && selected?.record.job_id === run.job_id }"
        >
          <button type="button" class="run-row" @click="open(run)">
            <span class="badge" :class="`state-${run.state}`">{{ t(`state.${run.state}`) }}</span>
            <span class="run-main">
              {{ nameOf(run.job_id) }}
              <span v-if="run.dry_run" class="tag">{{ t("journal.preview") }}</span>
            </span>
            <span class="muted">{{ formatDate(run.started_at, locale) }}</span>
          </button>
        </li>
      </ul>

      <div v-if="selected" class="card detail-pane">
        <h2>{{ nameOf(selected.record.job_id) }}</h2>
        <p class="muted">{{ formatDate(selected.record.started_at, locale) }}</p>
        <p>
          <span class="badge" :class="`state-${selected.record.state}`">{{ t(`state.${selected.record.state}`) }}</span>
          · {{ t("journal.transferred", { count: selected.record.transferred_files }) }}
          <template v-if="selected.record.file_errors > 0">
            · <span class="error">{{ t("journal.errors", { count: selected.record.file_errors }) }}</span>
          </template>
        </p>

        <template v-if="selected.file_issues.length > 0">
          <h3>{{ t("journal.problemFiles") }}</h3>
          <ul class="issues">
            <li v-for="(issue, i) in selected.file_issues" :key="i">
              <code class="break">{{ issue.object }}</code>
              <span class="muted block">{{ issue.message }}</span>
            </li>
          </ul>
          <p v-if="selected.record.file_errors > selected.file_issues.length" class="muted">
            {{ t("journal.more", { count: selected.record.file_errors - selected.file_issues.length }) }}
          </p>
        </template>

        <template v-if="selected.messages.length > 0">
          <h3>{{ t("journal.messages") }}</h3>
          <ul class="issues">
            <li v-for="(message, i) in selected.messages" :key="i" class="break">{{ message }}</li>
          </ul>
        </template>

        <button type="button" @click="copyReport">
          {{ copied ? t("journal.copied") : t("journal.copy") }}
        </button>
        <details v-if="selected.command" class="advanced">
          <summary>{{ t("editor.advanced") }}</summary>
          <pre class="command">{{ selected.command }}</pre>
        </details>
      </div>
    </div>
  </section>
</template>
