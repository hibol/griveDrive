<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { getSnapshot, onSnapshot, runJobNow, setAutostart, setLanguage } from "./api";
import JobCard from "./components/JobCard.vue";
import type { Language, Snapshot } from "./types";

const { t, locale } = useI18n();

const snapshot = ref<Snapshot | null>(null);
// Errors of commands (e.g. cannot save the settings), shown under the title.
const commandError = ref<string | null>(null);

// The Rust side is the source of truth: the language comes from config.toml.
watch(
  () => snapshot.value?.language,
  (language) => {
    if (language) locale.value = language;
  },
);

let stopListening: (() => void) | null = null;

onMounted(async () => {
  stopListening = await onSnapshot((next) => (snapshot.value = next));
  snapshot.value = await getSnapshot();
});
onUnmounted(() => stopListening?.());

const jobs = computed(() => snapshot.value?.overview.jobs ?? []);

async function attempt(action: () => Promise<void>) {
  commandError.value = null;
  try {
    await action();
  } catch (error) {
    commandError.value = String(error);
  }
}

const onLanguage = (event: Event) =>
  attempt(() => setLanguage((event.target as HTMLSelectElement).value as Language));
const onAutostart = (event: Event) =>
  attempt(() => setAutostart((event.target as HTMLInputElement).checked));
</script>

<template>
  <main v-if="snapshot">
    <h1>{{ t("app.title") }}</h1>

    <p v-if="snapshot.config_error" class="banner error">
      {{ t("configError", { message: snapshot.config_error }) }}
    </p>
    <p v-if="commandError" class="banner error">{{ commandError }}</p>

    <section v-if="jobs.length > 0" class="jobs">
      <JobCard v-for="job in jobs" :key="job.id" :job="job" @backup-now="attempt(() => runJobNow(job.id))" />
    </section>
    <section v-else-if="!snapshot.config_error" class="empty">
      <h2>{{ t("empty.title") }}</h2>
      <p>{{ t("empty.hint") }}</p>
    </section>

    <section class="settings">
      <h2>{{ t("settings.title") }}</h2>
      <label>
        {{ t("settings.language") }}
        <select :value="snapshot.language" @change="onLanguage">
          <option value="en">{{ t("languages.en") }}</option>
          <option value="fr">{{ t("languages.fr") }}</option>
        </select>
      </label>
      <label class="check">
        <input type="checkbox" :checked="snapshot.autostart" @change="onAutostart" />
        {{ t("settings.autostart") }}
      </label>
    </section>
  </main>
</template>
