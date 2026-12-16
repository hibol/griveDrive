<script setup lang="ts">
import { computed, onMounted, onUnmounted, watch } from "vue";
import { useI18n } from "vue-i18n";
import { onNavigate, takePendingView } from "./api";
import { flags, go, goByName, route } from "./nav";
import { jobs, snapshot, startStore } from "./store";
import Dashboard from "./views/Dashboard.vue";
import JobEditor from "./views/JobEditor.vue";
import Journal from "./views/Journal.vue";
import Settings from "./views/Settings.vue";
import Wizard from "./views/Wizard.vue";

const { t, locale } = useI18n();

// The Rust side is the source of truth: the language comes from config.toml.
watch(
  () => snapshot.value?.language,
  (language) => {
    if (language) locale.value = language;
  },
);

// First opening with nothing configured: start the assistant (once).
watch(
  () => [snapshot.value !== null, jobs.value.length] as const,
  ([loaded, count]) => {
    if (loaded && count === 0 && route.view === "dashboard" && !flags.wizardDismissed) go("wizard");
  },
);

const stops: (() => void)[] = [];
onMounted(async () => {
  stops.push(await startStore());
  stops.push(await onNavigate(goByName));
  // The tray menu may have asked for a screen before this window existed.
  const pending = await takePendingView();
  if (pending) goByName(pending);
});
onUnmounted(() => stops.forEach((stop) => stop()));

const tab = computed(() => {
  switch (route.view) {
    case "journal":
      return "journal";
    case "settings":
      return "settings";
    default:
      return "dashboard";
  }
});
</script>

<template>
  <main v-if="snapshot">
    <nav class="tabs">
      <strong class="brand">{{ t("app.title") }}</strong>
      <button type="button" :class="{ active: tab === 'dashboard' }" @click="go('dashboard')">
        {{ t("nav.backups") }}
      </button>
      <button type="button" :class="{ active: tab === 'journal' }" @click="go('journal')">
        {{ t("nav.journal") }}
      </button>
      <button type="button" :class="{ active: tab === 'settings' }" @click="go('settings')">
        {{ t("nav.settings") }}
      </button>
    </nav>

    <p v-if="snapshot.config_error" class="banner error">
      {{ t("configError", { message: snapshot.config_error }) }}
    </p>

    <Dashboard v-if="route.view === 'dashboard'" />
    <Wizard v-else-if="route.view === 'wizard'" />
    <JobEditor v-else-if="route.view === 'editor' && route.jobId" :key="route.jobId" :job-id="route.jobId" />
    <Journal v-else-if="route.view === 'journal'" :key="route.jobId ?? 'all'" :job-id="route.jobId" />
    <Settings v-else-if="route.view === 'settings'" />
  </main>
</template>
