<script setup lang="ts">
// Google sign-in. The browser is opened by the Rust side; this component shows
// the progress and the result. The client secret is typed (or read from the
// file Google gives) and goes straight to the Rust side: it is never kept here.
import { onBeforeUnmount, onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import {
  cancelConnect,
  describeError,
  onConnectFinished,
  onConnectUrl,
  startConnect,
} from "../api";
import type { ClientInput, ConnectFinished } from "../types";

const props = defineProps<{
  remote: string;
  /** Reconnect with the client already stored: no form. */
  reuseClient?: boolean;
}>();
const emit = defineEmits<{ connected: [] }>();

const { t } = useI18n();
const phase = ref<"form" | "waiting" | "done">(props.reuseClient ? "form" : "form");
const json = ref("");
const clientId = ref("");
const clientSecret = ref("");
const url = ref<string | null>(null);
const result = ref<ConnectFinished | null>(null);
const error = ref<string | null>(null);
const showGuide = ref(false);

const unlisten: (() => void)[] = [];
onMounted(async () => {
  unlisten.push(await onConnectUrl((address) => (url.value = address)));
  unlisten.push(
    await onConnectFinished((finished) => {
      result.value = finished;
      phase.value = "done";
      // The typed secret is not needed any more.
      json.value = clientSecret.value = "";
      if (finished.result === "connected") emit("connected");
    }),
  );
});
onBeforeUnmount(() => unlisten.forEach((stop) => stop()));

async function readFile(event: Event) {
  const file = (event.target as HTMLInputElement).files?.[0];
  if (file) json.value = await file.text();
}

async function start() {
  error.value = null;
  url.value = null;
  result.value = null;
  let client: ClientInput | null = null;
  if (!props.reuseClient) {
    client = json.value.trim()
      ? { json: json.value }
      : { client_id: clientId.value, client_secret: clientSecret.value };
  }
  try {
    await startConnect(props.remote, client);
    phase.value = "waiting";
  } catch (e) {
    error.value = describeError(e).message;
  }
}

async function cancel() {
  await cancelConnect();
}
</script>

<template>
  <div class="connect">
    <template v-if="phase === 'form'">
      <template v-if="!reuseClient">
        <p>{{ t("connect.intro") }}</p>
        <button type="button" class="link" @click="showGuide = !showGuide">
          {{ showGuide ? "▾" : "▸" }} {{ t("connect.guideTitle") }}
        </button>
        <ol v-if="showGuide" class="guide">
          <li v-for="step in 6" :key="step">{{ t(`connect.guide.${step}`) }}</li>
        </ol>
        <label class="stack">
          {{ t("connect.file") }}
          <input type="file" accept=".json,application/json" @change="readFile" />
        </label>
        <p class="muted">{{ t("connect.or") }}</p>
        <label class="stack">
          {{ t("connect.clientId") }}
          <input v-model="clientId" type="text" spellcheck="false" autocomplete="off" />
        </label>
        <label class="stack">
          {{ t("connect.clientSecret") }}
          <input v-model="clientSecret" type="password" spellcheck="false" autocomplete="off" />
        </label>
      </template>
      <p v-else>{{ t("connect.reuse") }}</p>
      <p v-if="error" class="error">{{ error }}</p>
      <button type="button" class="primary" @click="start">{{ t("connect.start") }}</button>
    </template>

    <template v-else-if="phase === 'waiting'">
      <p>{{ t("connect.waiting") }}</p>
      <p v-if="url" class="muted">
        {{ t("connect.noBrowser") }} <code class="break">{{ url }}</code>
      </p>
      <button type="button" @click="cancel">{{ t("common.cancel") }}</button>
    </template>

    <template v-else>
      <p v-if="result?.result === 'connected'" class="ok">✓ {{ t("connect.connected") }}</p>
      <p v-else-if="result?.result === 'cancelled'">{{ t("connect.cancelled") }}</p>
      <p v-else class="error">
        {{ result?.result === "token_expired" ? t("errors.token_expired") : t("connect.failed") }}
        <span v-if="result?.message" class="muted break">{{ result.message }}</span>
      </p>
      <button v-if="result?.result !== 'connected'" type="button" @click="phase = 'form'">
        {{ t("connect.retry") }}
      </button>
    </template>
  </div>
</template>
