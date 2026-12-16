<script setup lang="ts">
import { onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import {
  checkConnection,
  describeError,
  getRcloneSettings,
  setAutostart,
  setLanguage,
  setRclonePath,
} from "../api";
import ConnectGoogle from "../components/ConnectGoogle.vue";
import { driveRemotes, snapshot } from "../store";
import type { Language, RcloneInfo } from "../types";

const { t } = useI18n();
const error = ref<string | null>(null);

// --- rclone
const rclone = ref<RcloneInfo | null>(null);
const rclonePath = ref("");
async function loadRclone() {
  try {
    const settings = await getRcloneSettings();
    rclone.value = settings.info;
    rclonePath.value = settings.configured_path ?? "";
  } catch (e) {
    error.value = describeError(e).message;
  }
}
async function applyRclonePath() {
  try {
    rclone.value = await setRclonePath(rclonePath.value);
  } catch (e) {
    error.value = describeError(e).message;
  }
}

// --- accounts
const checks = ref<Record<string, string>>({});
const reconnecting = ref<string | null>(null);
const adding = ref(false);
async function check(remote: string) {
  checks.value[remote] = "…";
  try {
    checks.value[remote] = await checkConnection(remote);
  } catch (e) {
    checks.value[remote] = `failed: ${describeError(e).message}`;
  }
}

async function attempt(action: () => Promise<unknown>) {
  error.value = null;
  try {
    await action();
  } catch (e) {
    error.value = describeError(e).message;
  }
}

onMounted(loadRclone);
</script>

<template>
  <section v-if="snapshot">
    <h1>{{ t("settings.title") }}</h1>
    <p v-if="error" class="banner error">{{ error }}</p>

    <div class="card">
      <h2>{{ t("settings.general") }}</h2>
      <label>
        {{ t("settings.language") }}
        <select
          :value="snapshot.language"
          @change="attempt(() => setLanguage(($event.target as HTMLSelectElement).value as Language))"
        >
          <option value="en">{{ t("languages.en") }}</option>
          <option value="fr">{{ t("languages.fr") }}</option>
        </select>
      </label>
      <label class="check">
        <input
          type="checkbox"
          :checked="snapshot.autostart"
          @change="attempt(() => setAutostart(($event.target as HTMLInputElement).checked))"
        />
        {{ t("settings.autostart") }}
      </label>
    </div>

    <div class="card">
      <h2>{{ t("settings.account") }}</h2>
      <p v-if="driveRemotes.length === 0" class="muted">{{ t("settings.noAccount") }}</p>
      <ul class="plain">
        <li v-for="remote in driveRemotes" :key="remote.name" class="account">
          <strong>{{ remote.name }}</strong>
          <button type="button" @click="check(remote.name)">{{ t("settings.checkConnection") }}</button>
          <button type="button" @click="reconnecting = reconnecting === remote.name ? null : remote.name">
            {{ t("settings.reconnect") }}
          </button>
          <span v-if="checks[remote.name] === 'connected'" class="ok">✓ {{ t("connect.connected") }}</span>
          <span v-else-if="checks[remote.name] === 'token_expired'" class="error">{{ t("errors.token_expired") }}</span>
          <span v-else-if="checks[remote.name]" class="muted break">{{ checks[remote.name] }}</span>
          <div v-if="reconnecting === remote.name" class="subpanel">
            <ConnectGoogle :remote="remote.name" reuse-client />
          </div>
        </li>
      </ul>
      <template v-if="driveRemotes.length === 0">
        <button v-if="!adding" type="button" class="primary" @click="adding = true">{{ t("settings.connect") }}</button>
        <ConnectGoogle v-else remote="gdrive" />
      </template>
    </div>

    <div class="card">
      <h2>rclone</h2>
      <p v-if="!rclone" class="muted">{{ t("browser.loading") }}</p>
      <p v-else-if="rclone.status === 'ready'" class="ok">
        ✓ {{ rclone.version }} <code class="muted">{{ rclone.path }}</code>
      </p>
      <p v-else class="error">{{ t(`wizard.rclone.${rclone.status}`) }}</p>
      <label class="stack">
        {{ t("settings.rclonePath") }}
        <span class="row">
          <input v-model="rclonePath" type="text" placeholder="/usr/local/bin/rclone" />
          <button type="button" @click="applyRclonePath">{{ t("common.apply") }}</button>
        </span>
      </label>
      <p class="hint">{{ t("settings.rclonePathHint") }}</p>
    </div>
  </section>
</template>
