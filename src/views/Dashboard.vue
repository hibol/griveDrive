<script setup lang="ts">
import { ref } from "vue";
import { useI18n } from "vue-i18n";
import { describeError, runJobNow, setJobPaused, stopJob } from "../api";
import JobCard from "../components/JobCard.vue";
import { go } from "../nav";
import { jobs } from "../store";

const { t } = useI18n();
const error = ref<string | null>(null);

async function attempt(action: () => Promise<void>) {
  error.value = null;
  try {
    await action();
  } catch (e) {
    error.value = describeError(e).message;
  }
}
</script>

<template>
  <section>
    <div class="title-row">
      <h1>{{ t("dashboard.title") }}</h1>
      <button type="button" class="primary" @click="go('wizard')">+ {{ t("dashboard.add") }}</button>
    </div>
    <p v-if="error" class="banner error">{{ error }}</p>

    <div v-if="jobs.length > 0" class="jobs">
      <JobCard
        v-for="job in jobs"
        :key="job.id"
        :job="job"
        @backup-now="attempt(() => runJobNow(job.id))"
        @stop="attempt(() => stopJob(job.id))"
        @toggle-pause="attempt(() => setJobPaused(job.id, !job.paused))"
        @edit="go('editor', job.id)"
        @journal="go('journal', job.id)"
        @reconnect="go('settings')"
      />
    </div>
    <div v-else class="card empty">
      <h2>{{ t("empty.title") }}</h2>
      <p>{{ t("empty.hint") }}</p>
      <button type="button" class="primary" @click="go('wizard')">{{ t("empty.start") }}</button>
    </div>
  </section>
</template>
