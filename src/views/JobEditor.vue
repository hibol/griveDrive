<script setup lang="ts">
import { onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { deleteJob, describeError, getJob, jobCommand, saveJob } from "../api";
import ExclusionsSection from "../components/ExclusionsSection.vue";
import ModeFields from "../components/ModeFields.vue";
import PathField from "../components/PathField.vue";
import PreviewPanel from "../components/PreviewPanel.vue";
import ScheduleFields from "../components/ScheduleFields.vue";
import { go, showTop } from "../nav";
import type { Job } from "../types";

const props = defineProps<{ jobId: string }>();
const { t } = useI18n();

const job = ref<Job | null>(null);
const error = ref<string | null>(null);
const warning = ref<string | null>(null);
const saving = ref(false);
const confirmDelete = ref(false);
const command = ref<string | null>(null);

onMounted(async () => {
  try {
    job.value = await getJob(props.jobId);
  } catch (e) {
    error.value = describeError(e).message;
  }
});

async function save() {
  if (!job.value) return;
  error.value = null;
  if (!job.value.name.trim() || !job.value.source.trim() || !job.value.destination.trim()) {
    error.value = t("editor.missing");
    showTop();
    return;
  }
  saving.value = true;
  try {
    const saved = await saveJob(job.value);
    if (saved.schedule_error) {
      // The changes are saved; only the automatic schedule is missing.
      warning.value = t("editor.scheduleFailed", { message: saved.schedule_error });
      showTop();
    } else {
      go("dashboard");
    }
  } catch (e) {
    error.value = describeError(e).message;
    showTop();
  } finally {
    saving.value = false;
  }
}

async function remove() {
  try {
    await deleteJob(props.jobId);
    go("dashboard");
  } catch (e) {
    error.value = describeError(e).message;
  }
}

async function showCommand() {
  if (job.value) command.value = await jobCommand(job.value);
}
</script>

<template>
  <section v-if="job">
    <div class="title-row">
      <h1>{{ t("editor.title", { name: job.name }) }}</h1>
    </div>
    <p v-if="error" class="banner error">{{ error }}</p>
    <div v-if="warning" class="banner warn-box">
      <p>{{ warning }}</p>
      <button type="button" @click="go('dashboard')">{{ t("common.close") }}</button>
    </div>

    <div class="card">
      <h2>{{ t("editor.basics") }}</h2>
      <label class="stack">
        {{ t("editor.name") }}
        <input v-model="job.name" type="text" />
      </label>
      <div class="stack">
        <span>{{ t("editor.source") }}</span>
        <PathField v-model="job.source" kind="local" />
      </div>
      <div class="stack">
        <span>{{ t("editor.destination") }}</span>
        <PathField v-model="job.destination" kind="remote" :remote="job.remote" />
      </div>
    </div>

    <div class="card">
      <h2>{{ t("editor.exclusions") }}</h2>
      <ExclusionsSection :job="job" />
    </div>

    <div class="card">
      <h2>{{ t("editor.mode") }}</h2>
      <ModeFields :job="job" />
    </div>

    <div class="card">
      <h2>{{ t("editor.schedule") }}</h2>
      <ScheduleFields :job="job" />
    </div>

    <div class="card">
      <h2>{{ t("editor.preview") }}</h2>
      <PreviewPanel :job="job" />
    </div>

    <details class="card" @toggle="showCommand">
      <summary>{{ t("editor.advanced") }}</summary>
      <p class="hint">{{ t("editor.advancedHint") }}</p>
      <pre v-if="command" class="command">{{ command }}</pre>
    </details>

    <div class="card danger-zone">
      <template v-if="!confirmDelete">
        <button type="button" class="danger" @click="confirmDelete = true">{{ t("editor.delete") }}</button>
      </template>
      <template v-else>
        <p>{{ t("editor.deleteText") }}</p>
        <button type="button" class="danger" @click="remove">{{ t("editor.deleteConfirm") }}</button>
        <button type="button" @click="confirmDelete = false">{{ t("common.cancel") }}</button>
      </template>
    </div>

    <div class="footer-bar">
      <button type="button" class="primary" :disabled="saving" @click="save">{{ t("common.save") }}</button>
      <button type="button" @click="go('dashboard')">{{ t("common.cancel") }}</button>
    </div>
  </section>
  <p v-else-if="error" class="banner error">{{ error }}</p>
</template>
