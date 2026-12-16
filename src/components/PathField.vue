<script setup lang="ts">
// A text box with a "Browse" button that opens a FolderBrowser below it.
import { ref } from "vue";
import { useI18n } from "vue-i18n";
import { homeDir, listLocalDirs, listRemoteDirs } from "../api";
import FolderBrowser from "./FolderBrowser.vue";

const props = defineProps<{
  modelValue: string;
  kind: "local" | "remote";
  /** The rclone remote to browse (kind = "remote"). */
  remote?: string;
}>();
const emit = defineEmits<{ "update:modelValue": [path: string] }>();

const { t } = useI18n();
const browsing = ref(false);
const root = ref("");

async function open() {
  root.value = props.kind === "local" ? await homeDir() : "";
  browsing.value = true;
}
const load = (path: string) =>
  props.kind === "local" ? listLocalDirs(path) : listRemoteDirs(props.remote ?? "", path);
</script>

<template>
  <div class="path-field">
    <div class="row">
      <input
        type="text"
        :value="modelValue"
        spellcheck="false"
        :placeholder="kind === 'local' ? '/home/…' : t('browser.remotePlaceholder')"
        @input="emit('update:modelValue', ($event.target as HTMLInputElement).value)"
      />
      <button type="button" @click="open">{{ t("browser.browse") }}</button>
    </div>
    <FolderBrowser
      v-if="browsing"
      :root="root"
      :label="kind === 'remote' ? 'Drive:' : ''"
      :model-value="modelValue"
      :load="load"
      @update:model-value="emit('update:modelValue', $event)"
      @close="browsing = false"
    />
  </div>
</template>
