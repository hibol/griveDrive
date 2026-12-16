<script setup lang="ts">
import { ref } from "vue";
import { useI18n } from "vue-i18n";
import { describeError, previewJob } from "../api";
import { formatBytes } from "../format";
import type { Job, Preview } from "../types";

const props = defineProps<{ job: Job }>();
const { t, locale } = useI18n();
const running = ref(false);
const preview = ref<Preview | null>(null);
const error = ref<string | null>(null);

async function run() {
  running.value = true;
  preview.value = null;
  error.value = null;
  try {
    preview.value = await previewJob(props.job);
  } catch (e) {
    const failure = describeError(e);
    error.value = failure.kind === "token_expired" ? t("errors.token_expired") : failure.message;
  } finally {
    running.value = false;
  }
}
</script>

<template>
  <div class="preview">
    <button type="button" :disabled="running" @click="run">
      {{ running ? t("preview.running") : t("preview.run") }}
    </button>
    <p class="hint">{{ t("preview.hint") }}</p>

    <p v-if="error" class="error">{{ error }}</p>
    <template v-if="preview">
      <p v-if="preview.status === 'offline'" class="warn">{{ t("preview.offline") }}</p>
      <p v-else-if="preview.status === 'failed'" class="error">
        {{ preview.error ? t(`errors.${preview.error.kind}`) : t("preview.failed") }}
      </p>
      <template v-else>
        <p v-if="preview.would_copy_files === 0 && preview.would_delete_files === 0" class="ok">
          {{ t("preview.nothing") }}
        </p>
        <ul v-else class="stats">
          <li>
            {{
              t("preview.copy", {
                files: preview.would_copy_files,
                size: formatBytes(preview.would_copy_bytes, locale),
              })
            }}
          </li>
          <li v-if="preview.would_delete_files > 0" class="warn">
            {{ t("preview.delete", { files: preview.would_delete_files }) }}
          </li>
        </ul>
        <p v-if="preview.file_errors > 0" class="warn">
          {{ t("preview.fileErrors", { count: preview.file_errors }) }}
        </p>
        <details v-if="preview.samples.length > 0">
          <summary>{{ t("preview.examples") }}</summary>
          <ul class="samples">
            <li v-for="(sample, index) in preview.samples" :key="index">
              <span class="tag">{{ sample.action }}</span> {{ sample.object }}
            </li>
          </ul>
        </details>
      </template>
    </template>
  </div>
</template>
