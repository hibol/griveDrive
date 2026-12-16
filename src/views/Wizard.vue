<script setup lang="ts">
// First-run assistant: rclone → Google account → what and where → exclusions
// → schedule → summary with preview → activate (SPEC.md §5.2).
import { computed, onMounted, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import {
  checkConnection,
  describeError,
  getRcloneSettings,
  newJob,
  runJobNow,
  saveJob,
  setRclonePath,
} from "../api";
import ConnectGoogle from "../components/ConnectGoogle.vue";
import ExclusionsSection from "../components/ExclusionsSection.vue";
import PathField from "../components/PathField.vue";
import PreviewPanel from "../components/PreviewPanel.vue";
import ScheduleFields from "../components/ScheduleFields.vue";
import { flags, go, showTop } from "../nav";
import { driveRemotes } from "../store";
import type { Job, RcloneInfo } from "../types";

const { t } = useI18n();

const steps = ["rclone", "google", "where", "exclusions", "schedule", "summary"] as const;
const index = ref(0);
const step = computed(() => steps[index.value]);

const job = ref<Job | null>(null);
const error = ref<string | null>(null);
const busy = ref(false);
const backupAfter = ref(true);
const warning = ref<string | null>(null);
// A message about a missing field is stale as soon as the person edits the job.
watch(job, () => (error.value = null), { deep: true });

// --- step 1: rclone
const rclone = ref<RcloneInfo | null>(null);
const rclonePath = ref("");
async function checkRclone() {
  busy.value = true;
  try {
    const settings = await getRcloneSettings();
    rclone.value = settings.info;
    rclonePath.value = settings.configured_path ?? "";
  } catch (e) {
    error.value = describeError(e).message;
  } finally {
    busy.value = false;
  }
}
async function applyRclonePath() {
  try {
    rclone.value = await setRclonePath(rclonePath.value);
  } catch (e) {
    error.value = describeError(e).message;
  }
}

// --- step 2: Google
const connection = ref<string | null>(null);
async function check() {
  if (!job.value) return;
  connection.value = null;
  try {
    connection.value = await checkConnection(job.value.remote);
  } catch (e) {
    connection.value = `failed: ${describeError(e).message}`;
  }
}
const hasAccount = computed(() => driveRemotes.value.length > 0);
// When the account appears (just connected, or already there), use it.
watch(
  driveRemotes,
  (remotes) => {
    if (job.value && remotes.length > 0 && !remotes.some((r) => r.name === job.value?.remote)) {
      job.value.remote = remotes[0].name;
    }
  },
  { immediate: true },
);

onMounted(async () => {
  job.value = await newJob();
  await checkRclone();
});

// --- navigation
function problem(): string | null {
  if (!job.value) return t("wizard.loading");
  if (step.value === "rclone" && rclone.value?.status !== "ready") return t("wizard.needRclone");
  if (step.value === "google" && !hasAccount.value) return t("wizard.needAccount");
  if (step.value === "where") {
    if (!job.value.name.trim() || !job.value.source.trim() || !job.value.destination.trim()) {
      return t("editor.missing");
    }
  }
  return null;
}
function next() {
  error.value = problem();
  if (error.value) showTop();
  else index.value += 1;
}
function back() {
  error.value = null;
  index.value -= 1;
}
function cancel() {
  flags.wizardDismissed = true;
  go("dashboard");
}

async function activate() {
  if (!job.value) return;
  busy.value = true;
  error.value = null;
  try {
    const saved = await saveJob(job.value);
    if (backupAfter.value) await runJobNow(saved.job.id);
    flags.wizardDismissed = true;
    if (saved.schedule_error) {
      warning.value = t("editor.scheduleFailed", { message: saved.schedule_error });
      showTop();
    } else {
      go("dashboard");
    }
  } catch (e) {
    error.value = describeError(e).message;
    showTop();
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <section>
    <div class="title-row">
      <h1>{{ t("wizard.title") }}</h1>
      <span class="muted">{{ t("wizard.stepOf", { n: index + 1, total: steps.length }) }}</span>
    </div>
    <p v-if="error" class="banner error">{{ error }}</p>
    <div v-if="warning" class="banner warn-box">
      <p>{{ warning }}</p>
      <button type="button" @click="go('dashboard')">{{ t("common.close") }}</button>
    </div>

    <div v-if="job" class="card">
      <h2>{{ t(`wizard.steps.${step}`) }}</h2>

      <!-- 1. rclone -->
      <template v-if="step === 'rclone'">
        <p v-if="!rclone" class="muted">{{ t("browser.loading") }}</p>
        <p v-else-if="rclone.status === 'ready'" class="ok">
          ✓ {{ t("wizard.rcloneReady", { version: rclone.version ?? "" }) }}
        </p>
        <template v-else>
          <p class="error">{{ t(`wizard.rclone.${rclone.status}`) }}</p>
          <p v-if="rclone.message" class="muted">{{ rclone.message }}</p>
          <p>{{ t("wizard.rcloneInstall") }}</p>
          <label class="stack">
            {{ t("settings.rclonePath") }}
            <span class="row">
              <input v-model="rclonePath" type="text" placeholder="/usr/local/bin/rclone" />
              <button type="button" @click="applyRclonePath">{{ t("common.apply") }}</button>
            </span>
          </label>
          <button type="button" :disabled="busy" @click="checkRclone">{{ t("wizard.checkAgain") }}</button>
        </template>
      </template>

      <!-- 2. Google -->
      <template v-else-if="step === 'google'">
        <template v-if="hasAccount">
          <p class="ok">✓ {{ t("wizard.accountReady", { name: job.remote }) }}</p>
          <button type="button" @click="check">{{ t("settings.checkConnection") }}</button>
          <p v-if="connection === 'connected'" class="ok">{{ t("connect.connected") }}</p>
          <p v-else-if="connection === 'token_expired'" class="error">{{ t("errors.token_expired") }}</p>
          <p v-else-if="connection" class="error">{{ connection }}</p>
        </template>
        <ConnectGoogle v-else :remote="job.remote" />
      </template>

      <!-- 3. what and where -->
      <template v-else-if="step === 'where'">
        <label class="stack">
          {{ t("editor.name") }}
          <input v-model="job.name" type="text" :placeholder="t('wizard.namePlaceholder')" />
        </label>
        <div class="stack">
          <span>{{ t("editor.source") }}</span>
          <PathField v-model="job.source" kind="local" />
        </div>
        <div class="stack">
          <span>{{ t("editor.destination") }}</span>
          <PathField v-model="job.destination" kind="remote" :remote="job.remote" />
          <span class="hint">{{ t("wizard.destinationHint") }}</span>
        </div>
      </template>

      <!-- 4. exclusions -->
      <ExclusionsSection v-else-if="step === 'exclusions'" :job="job" />

      <!-- 5. schedule -->
      <ScheduleFields v-else-if="step === 'schedule'" :job="job" />

      <!-- 6. summary -->
      <template v-else>
        <dl class="summary">
          <dt>{{ t("editor.name") }}</dt>
          <dd>{{ job.name }}</dd>
          <dt>{{ t("editor.source") }}</dt>
          <dd><code>{{ job.source }}</code></dd>
          <dt>{{ t("editor.destination") }}</dt>
          <dd><code>Drive:{{ job.destination }}</code></dd>
          <dt>{{ t("wizard.excludedFolders") }}</dt>
          <dd>{{ job.exclude.paths.length }}</dd>
          <dt>{{ t("schedule.frequency") }}</dt>
          <dd>
            {{ job.schedule.frequency === "daily" ? t("schedule.daily") : t("schedule.weekly") }}
            · {{ job.schedule.time }}
          </dd>
        </dl>
        <PreviewPanel :job="job" />
        <label class="check">
          <input v-model="backupAfter" type="checkbox" />
          {{ t("wizard.backupAfter") }}
        </label>
      </template>
    </div>

    <div class="footer-bar">
      <button v-if="index > 0" type="button" @click="back">{{ t("common.back") }}</button>
      <button v-if="step !== 'summary'" type="button" class="primary" @click="next">
        {{ t("common.next") }}
      </button>
      <button v-else type="button" class="primary" :disabled="busy" @click="activate">
        {{ t("wizard.activate") }}
      </button>
      <button type="button" @click="cancel">{{ t("common.cancel") }}</button>
    </div>
  </section>
</template>
