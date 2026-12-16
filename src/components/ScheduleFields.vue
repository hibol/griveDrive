<script setup lang="ts">
import { useI18n } from "vue-i18n";
import type { Job, Weekday } from "../types";

// The form edits the job being edited, in place.
defineProps<{ job: Job }>();
const { t } = useI18n();
const weekdays: Weekday[] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

function onFrequency(job: Job, frequency: "daily" | "weekly") {
  job.schedule.frequency = frequency;
  // A weekly schedule needs a day (the configuration is refused without one).
  if (frequency === "weekly" && !job.schedule.weekday) job.schedule.weekday = "mon";
}
</script>

<template>
  <div class="fields">
    <label>
      {{ t("schedule.frequency") }}
      <select
        :value="job.schedule.frequency"
        @change="onFrequency(job, ($event.target as HTMLSelectElement).value as 'daily' | 'weekly')"
      >
        <option value="daily">{{ t("schedule.daily") }}</option>
        <option value="weekly">{{ t("schedule.weekly") }}</option>
      </select>
    </label>
    <label v-if="job.schedule.frequency === 'weekly'">
      {{ t("schedule.weekday") }}
      <select v-model="job.schedule.weekday">
        <option v-for="day in weekdays" :key="day" :value="day">{{ t(`schedule.days.${day}`) }}</option>
      </select>
    </label>
    <label>
      {{ t("schedule.time") }}
      <input v-model="job.schedule.time" type="time" required />
    </label>
    <label>
      {{ t("schedule.profile") }}
      <select v-model="job.profile">
        <option value="prudent">{{ t("schedule.profiles.prudent") }}</option>
        <option value="normal">{{ t("schedule.profiles.normal") }}</option>
        <option value="rapide">{{ t("schedule.profiles.rapide") }}</option>
      </select>
    </label>
    <label class="check">
      <input v-model="job.schedule.ac_power_only" type="checkbox" />
      {{ t("schedule.acOnly") }}
    </label>
    <label class="check">
      <input v-model="job.schedule.skip_on_metered" type="checkbox" />
      {{ t("schedule.skipMetered") }}
    </label>
    <p class="hint">{{ t("schedule.catchUp") }}</p>
  </div>
</template>
