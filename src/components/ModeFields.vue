<script setup lang="ts">
// `copy` never deletes on Drive. `sync` mirrors the source and can delete, so
// switching to it needs an explicit tick (CLAUDE.md, principle 3).
import { ref } from "vue";
import { useI18n } from "vue-i18n";
import type { Job } from "../types";

const props = defineProps<{ job: Job }>();
const { t } = useI18n();
// Opening an existing `sync` job does not ask again: the choice was made.
const confirmed = ref(props.job.mode === "sync");

function choose(mode: "copy" | "sync") {
  if (mode === "copy") {
    props.job.mode = "copy";
    confirmed.value = false;
  } else if (confirmed.value) {
    props.job.mode = "sync";
  } else {
    pending.value = true;
  }
}
const pending = ref(false);

function confirm() {
  confirmed.value = true;
  pending.value = false;
  props.job.mode = "sync";
}
</script>

<template>
  <div class="fields">
    <label class="radio">
      <input type="radio" :checked="job.mode === 'copy'" @change="choose('copy')" />
      <span>
        <strong>{{ t("mode.copy") }}</strong>
        <span class="hint block">{{ t("mode.copyHint") }}</span>
      </span>
    </label>
    <label class="radio">
      <input type="radio" :checked="job.mode === 'sync'" @change="choose('sync')" />
      <span>
        <strong>{{ t("mode.sync") }}</strong>
        <span class="hint block">{{ t("mode.syncHint") }}</span>
      </span>
    </label>

    <div v-if="pending" class="banner warn-box">
      <p>{{ t("mode.confirmText") }}</p>
      <button type="button" class="danger" @click="confirm">{{ t("mode.confirmButton") }}</button>
      <button type="button" @click="pending = false">{{ t("common.cancel") }}</button>
    </div>

    <label v-if="job.mode === 'sync'" class="stack">
      {{ t("mode.maxDelete") }}
      <input v-model.number="job.max_delete" type="number" min="1" />
    </label>
  </div>
</template>
