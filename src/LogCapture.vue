<script setup>
import {
  computed,
  nextTick,
  onActivated,
  onBeforeUnmount,
  ref,
  shallowRef,
  watch,
} from "vue";
import { Channel, invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { basename } from "./actions";
import { packageFromBadging } from "./resultFields";
import { useT } from "./i18n";
import ChatWorkspace from "./ChatWorkspace.vue";
import HistoryDialog from "./HistoryDialog.vue";
import { logChat } from "./chat";
import {
  estimateTokens,
  listConfiguredModels,
  modelName,
  selectedDevice,
  timestamp,
} from "./models";
import DropArt from "./DropArt.vue";
import Icon from "./Icon.vue";

const props = defineProps({
  apk: String,
  dragging: Boolean,
  filterState: {
    type: Object,
    default: () => ({
      active: false,
      keyword: "",
      tag: "",
      level: "",
      incidents: false,
      total: 0,
      loading: false,
    }),
  },
});
const emit = defineEmits([
  "apk-selected",
  "source",
  "navigate",
  "busy",
  "line",
  "status",
  "reset",
]);
const { t, locale } = useT();
const manual = defineModel("manual", { required: true });
const imported = defineModel("imported", { required: true });
const multiProcess = defineModel("multiProcess", { default: false });
const importing = ref(false);
const importError = ref("");
const packageName = ref("");
const directory = ref("");
const devices = ref([]);
const serial = ref("");
const refreshBusy = ref(false);
const inspecting = ref(false);
const clear = ref(false);
const uidSupportCache = ref({});
const uidChecking = ref(false);
let uidProbeSeq = 0;
const clearDialog = ref();
const deviceError = ref("");
const packageError = ref("");
const error = ref("");
const deviceTask = ref("");
const deviceMessage = ref("");
const recording = ref(false);
const stopping = ref(false);
const phase = ref("");
const output = ref("");
const completed = ref(null);
const issue = ref("");
const chatOpen = defineModel("chatOpen", { required: true });
const session = shallowRef(null);
const historyDialog = ref();
const reviewedAgain = ref(false);
const logDialog = ref();
watch(chatOpen, () =>
  nextTick(() => {
    const scroller =
      document.querySelector(".stage-scroll") || document.querySelector("main");
    if (scroller) scroller.scrollTop = 0;
  }),
);
const aiError = ref("");
const preparing = ref(false);
const analyzing = ref(false);
const configuredList = ref([]);
const selectedModelKey = ref("");
const activeChoice = computed(
  () =>
    configuredList.value.find((item) => item.key === selectedModelKey.value) ||
    configuredList.value[0] ||
    null,
);
const provider = computed(() => activeChoice.value?.provider || null);
const model = computed(() => activeChoice.value?.model || "");
const logSummary = ref(null);
const summaryLoading = ref(false);
let summarySeq = 0;
const scope = ref("full");
let scopeUserPicked = false;
const draft = ref();
const sendDialog = ref();

const hasErrorsOrIncidents = computed(
  () =>
    (logSummary.value?.errorLines ?? 0) > 0 ||
    (logSummary.value?.incidentLines ?? 0) > 0,
);
const filterAvailable = computed(
  () => Boolean(props.filterState?.active && props.filterState.total > 0),
);
const activeFilterSpec = computed(() => ({
  keyword: props.filterState?.keyword || "",
  tag: props.filterState?.tag || "",
  level: props.filterState?.level || "",
  incidents: Boolean(props.filterState?.incidents),
}));
const quickPresets = computed(() => [
  {
    id: "crash",
    label: t("logcat.presets.crashLabel"),
    prompt: t("logcat.presets.crashPrompt"),
  },
  {
    id: "anr",
    label: t("logcat.presets.anrLabel"),
    prompt: t("logcat.presets.anrPrompt"),
  },
  {
    id: "network",
    label: t("logcat.presets.networkLabel"),
    prompt: t("logcat.presets.networkPrompt"),
  },
  {
    id: "startup",
    label: t("logcat.presets.startupLabel"),
    prompt: t("logcat.presets.startupPrompt"),
  },
  {
    id: "errors",
    label: t("logcat.presets.errorsLabel"),
    prompt: t("logcat.presets.errorsPrompt"),
  },
]);
const scopeHint = computed(() => {
  if (scope.value === "errors") {
    return hasErrorsOrIncidents.value
      ? t("logcat.scopeHintErrors")
      : t("logcat.scopeHintErrorsEmpty");
  }
  if (scope.value === "filtered") {
    return filterAvailable.value
      ? t("logcat.scopeHintFiltered", {
          count: props.filterState.total.toLocaleString(),
        })
      : t("logcat.scopeHintFilteredEmpty");
  }
  return t("logcat.scopeHintFull");
});
const canReview = computed(
  () =>
    !busy.value &&
    Boolean(completed.value?.lines) &&
    Boolean(issue.value.trim()) &&
    !(scope.value === "errors" && logSummary.value && !hasErrorsOrIncidents.value) &&
    !(scope.value === "filtered" && !filterAvailable.value),
);

function countLines(text) {
  const str = String(text || "");
  if (!str) return 0;
  let lines = str.endsWith("\n") ? 0 : 1;
  for (let i = 0; i < str.length; i++) if (str[i] === "\n") lines++;
  return lines;
}

const draftLines = computed(() =>
  draft.value ? countLines(draft.value.log) : 0,
);
const draftBytes = computed(() =>
  draft.value ? new Blob([draft.value.log]).size : 0,
);
const draftTokens = computed(() =>
  draft.value
    ? estimateTokens(draft.value.log) + estimateTokens(draft.value.issue)
    : 0,
);
const draftNearLimit = computed(() => {
  const limit = provider.value?.context_tokens;
  return Boolean(limit && draftTokens.value >= limit * 0.85);
});

function scopeLabel(value) {
  if (value === "errors") return t("logcat.scopeErrors");
  if (value === "filtered") return t("logcat.scopeFiltered");
  return t("logcat.scopeFull");
}

function chooseScope(next) {
  if (next === "errors" && logSummary.value && !hasErrorsOrIncidents.value) return;
  if (next === "filtered" && !filterAvailable.value) return;
  scope.value = next;
  scopeUserPicked = true;
}

function applyPreset(preset) {
  issue.value = preset.prompt;
  aiError.value = "";
}

function openDialog(target) {
  const el =
    target && typeof target.showModal === "function" ? target : target?.value;
  if (!el || el.open) return;
  el.showModal();
  nextTick(() => el.focus({ preventScroll: true }));
}

function modelOptionLabel(item) {
  const name = modelName(item.model);
  const providerLabel = item.label || item.id;
  if (name.toLowerCase().startsWith(providerLabel.toLowerCase())) {
    return name;
  }
  return `${name} · ${providerLabel}`;
}

async function loadLogSummary(path) {
  const seq = ++summarySeq;
  if (!path) {
    logSummary.value = null;
    summaryLoading.value = false;
    return;
  }
  summaryLoading.value = true;
  try {
    const result = await invoke("log_summary", { path });
    if (seq !== summarySeq) return;
    logSummary.value = result;
    if (!scopeUserPicked) {
      const hasIssues = result.errorLines > 0 || result.incidentLines > 0;
      scope.value = hasIssues && result.totalLines > 300 ? "errors" : "full";
    } else if (
      scope.value === "errors" &&
      result.errorLines === 0 &&
      result.incidentLines === 0
    ) {
      scope.value = "full";
    }
  } catch {
    if (seq === summarySeq) logSummary.value = null;
  } finally {
    if (seq === summarySeq) summaryLoading.value = false;
  }
}

watch(
  () => completed.value?.path,
  (path) => {
    scopeUserPicked = false;
    scope.value = "full";
    logSummary.value = null;
    if (path) void loadLogSummary(path);
  },
);

watch(
  () => [filterAvailable.value, props.filterState?.loading],
  ([available, loading]) => {
    if (scope.value === "filtered" && !available && !loading) {
      scope.value =
        hasErrorsOrIncidents.value && (logSummary.value?.totalLines ?? 0) > 300
          ? "errors"
          : "full";
    }
  },
);
const busy = computed(
  () =>
    recording.value ||
    importing.value ||
    preparing.value ||
    analyzing.value ||
    !!deviceTask.value,
);
const ready = computed(
  () =>
    serial.value &&
    packageName.value.trim() &&
    !inspecting.value &&
    !refreshBusy.value &&
    (manual.value ? directory.value : props.apk),
);
const uidSupported = computed(() => {
  if (!serial.value) return null;
  const cached = uidSupportCache.value[serial.value];
  return typeof cached === "boolean" ? cached : null;
});
const uidBlocked = computed(() => uidSupported.value === false);
const effectiveMultiProcess = computed(
  () => !uidBlocked.value && multiProcess.value,
);
let timer;
let pending = [];
watch(busy, (value) => emit("busy", value), { flush: "sync" });

async function probeUidSupport(targetSerial, force = false) {
  const seq = ++uidProbeSeq;
  if (!targetSerial) {
    uidChecking.value = false;
    return;
  }
  if (!force && typeof uidSupportCache.value[targetSerial] === "boolean") {
    uidChecking.value = false;
    return;
  }
  uidChecking.value = true;
  try {
    const supported = await invoke("device_uid_support", {
      serial: targetSerial,
    });
    if (seq === uidProbeSeq) {
      uidSupportCache.value = {
        ...uidSupportCache.value,
        [targetSerial]: Boolean(supported),
      };
    }
  } catch {
    if (seq === uidProbeSeq) {
      const next = { ...uidSupportCache.value };
      delete next[targetSerial];
      uidSupportCache.value = next;
    }
  } finally {
    if (seq === uidProbeSeq) uidChecking.value = false;
  }
}

watch(serial, (value) => {
  void probeUidSupport(value);
});

function deviceStateLabel(status) {
  return ["device", "offline", "unauthorized"].includes(status)
    ? t("logcat.states." + status)
    : status;
}

watch([serial, packageName, () => props.apk], () => {
  deviceMessage.value = "";
});
async function deviceAction(operation) {
  if (busy.value || !serial.value || !packageName.value.trim()) return;
  deviceTask.value = operation;
  deviceMessage.value = error.value = "";
  const onLog = new Channel();
  onLog.onmessage = (text) => emit("line", text);
  let launched = false;
  try {
    deviceMessage.value = await invoke("device_action", {
      request: {
        serial: serial.value,
        package: packageName.value.trim(),
        operation,
        apk: manual.value ? null : props.apk,
      },
      onLog,
    });
    emit("line", deviceMessage.value);
    launched = operation === "launch";
  } catch (e) {
    error.value = String(e);
    emit("line", error.value);
  } finally {
    deviceTask.value = "";
  }
  if (launched && ready.value && !busy.value) {
    void start();
  }
}

async function refreshDevices() {
  deviceError.value = "";
  refreshBusy.value = true;
  uidSupportCache.value = {};
  try {
    devices.value = await invoke("connected_devices");
    serial.value = selectedDevice(devices.value, serial.value);
    if (serial.value) void probeUidSupport(serial.value, true);
    if (!devices.value.some((d) => d.status === "device")) {
      deviceError.value = t("logcat.noDeviceError");
    }
  } catch (e) {
    serial.value = "";
    devices.value = [];
    deviceError.value = String(e);
  } finally {
    refreshBusy.value = false;
  }
}

async function refreshModel() {
  try {
    const { rows } = await listConfiguredModels();
    configuredList.value = rows;
    if (!rows.some((item) => item.key === selectedModelKey.value)) {
      selectedModelKey.value = rows[0]?.key || "";
    }
  } catch {
    configuredList.value = [];
    selectedModelKey.value = "";
  }
}

async function refreshHistoryStatus() {
  const current = session.value;
  if (!current?.history) return;
  try {
    const enabled = await invoke("history_active", { id: current.id });
    if (session.value === current && !enabled)
      session.value = { ...current, history: false };
  } catch {
    /* The native session also checks the policy before saving. */
  }
}
onActivated(() => {
  refreshHistoryStatus();
  if (!imported.value) refreshDevices();
  refreshModel();
});

function resetOutput() {
  if (session.value) closeChat();
  completed.value = null;
  output.value =
    phase.value =
    error.value =
    importError.value =
    aiError.value =
      "";
  emit("reset");
  emit("source", "");
}

async function importLog(dropped = null, allowApk = false) {
  if (busy.value) return;
  importing.value = true;
  importError.value = "";
  try {
    const result = await invoke("import_log", { dropped, allowApk });
    if (!result) return;
    if (result.apk) {
      // The parent ignores input changes while the picker is busy.
      importing.value = false;
      emit("apk-selected", result.apk);
      return;
    }
    const { preview, ...info } = result;
    if (completed.value) issue.value = "";
    resetOutput();
    imported.value = true;
    clear.value = false;
    completed.value = info;
    emit("source", info.path);
    emit("status", info.limited ? "previewOnly" : "imported");
    emit("line", preview);
    await nextTick();
    const scroller =
      document.querySelector(".stage-scroll") || document.querySelector("main");
    if (scroller) scroller.scrollTop = 0;
  } catch (e) {
    importError.value = String(e);
  } finally {
    importing.value = false;
  }
}
defineExpose({ importLog });

watch(
  [() => props.apk, manual, imported],
  async ([path, byName, fromFile], previous, onCleanup) => {
    if (fromFile) {
      inspecting.value = false;
      return;
    }
    if (previous?.[2]) {
      issue.value = "";
      invoke("release_import", { path: completed.value.path }).catch((e) => {
        error.value = String(e);
      });
      refreshDevices();
    }
    let current = true;
    onCleanup(() => {
      current = false;
    });
    resetOutput();
    packageError.value = packageName.value = "";
    inspecting.value = !byName && !!path;
    if (!inspecting.value) return;
    try {
      const onLog = new Channel();
      onLog.onmessage = (line) => {
        if (current && line.startsWith("[")) emit("line", line);
      };
      const data = await invoke("run_task", {
        request: { action: "inspect", input: path },
        onLog,
      });
      if (!current) return;
      packageName.value = packageFromBadging(data.badging);
      if (!packageName.value) packageError.value = t("logcat.noPackageError");
    } catch (e) {
      if (current)
        packageError.value =
          (e?.message || String(e)) + t("logcat.manualPackageSuffix");
    } finally {
      if (current) inspecting.value = false;
    }
  },
  { immediate: true },
);

async function chooseDirectory() {
  try {
    const path = await open({
      directory: true,
      title: t("logcat.chooseSaveDirTitle"),
    });
    if (path) directory.value = path;
  } catch (e) {
    error.value = String(e);
  }
}

function flush() {
  clearTimeout(timer);
  timer = null;
  if (pending.length) {
    emit("line", pending);
    pending = [];
  }
}
onBeforeUnmount(() => clearTimeout(timer));

async function start() {
  if (!ready.value || busy.value) return;
  if (clear.value && !clearDialog.value.open) {
    openDialog(clearDialog);
    return;
  }
  clearDialog.value.close();
  deviceMessage.value = "";
  resetOutput();
  recording.value = true;
  phase.value = t("logcat.checkingDevice");
  const onEvent = new Channel();
  onEvent.onmessage = ({ type, text }) => {
    if (type === "file") output.value = text;
    if (type === "status") phase.value = text;
    if (type === "log") {
      pending.push(...text.split(/\r?\n/));
      if (pending.length >= 80) flush();
      else if (!timer) timer = setTimeout(flush, 120);
    } else {
      flush();
      emit("line", type === "file" ? t("logcat.logFilePrefix") + text : text);
    }
  };
  const request = {
    apk: manual.value ? "" : props.apk,
    package: packageName.value.trim(),
    directory: directory.value,
    serial: serial.value,
    clear: clear.value,
    multiProcess: effectiveMultiProcess.value,
    timestamp: timestamp(),
  };
  clear.value = false;
  emit("status", "capturing");
  try {
    const result = await invoke("capture_logs", { request, onEvent });
    flush();
    completed.value = result;
    emit("source", result.path);
    output.value = result.path;
    phase.value = t("logcat.endedLines", { lines: result.lines });
    error.value = result.warning || "";
    emit("status", result.warning ? "interrupted" : "saved");
    emit("line", phase.value + " · " + result.path);
  } catch (e) {
    error.value = String(e);
    emit("line", error.value);
    phase.value = "";
    emit("status", "failed");
  } finally {
    recording.value = stopping.value = false;
  }
}

async function stop() {
  stopping.value = true;
  try {
    await invoke("stop_capture");
  } catch (e) {
    error.value = String(e);
    stopping.value = false;
  }
}

async function review() {
  if (busy.value) return;
  preparing.value = true;
  aiError.value = "";
  try {
    await refreshModel();
    if (
      !provider.value ||
      (!provider.value.isLocal &&
        !(await invoke("has_api_key", {
          id: provider.value.id,
          endpoint: provider.value.customEndpoint
            ? provider.value.endpoint
            : null,
        })))
    ) {
      aiError.value = t("logcat.needModelError");
      return;
    }
    reviewedAgain.value = false;
    draft.value = await invoke("analysis_preview", {
      path: session.value?.path ?? completed.value.path,
      issue: session.value ? "" : issue.value,
      previous: session.value?.id ?? null,
      scope: session.value ? "full" : scope.value,
      filter:
        !session.value && scope.value === "filtered"
          ? activeFilterSpec.value
          : null,
    });
    openDialog(sendDialog);
  } catch (e) {
    aiError.value = String(e);
  } finally {
    preparing.value = false;
  }
}

function formatBytes(bytes) {
  return bytes >= 1048576
    ? (bytes / 1048576).toFixed(2) + " MiB"
    : bytes >= 1024
      ? (bytes / 1024).toFixed(1) + " KiB"
      : bytes + " B";
}

function describeLog(log) {
  let lines = log.endsWith("\n") ? 0 : 1;
  for (let i = 0; i < log.length; i++) if (log[i] === "\n") lines++;
  return (
    lines.toLocaleString() +
    " " +
    t("logcat.linesUnit") +
    " · " +
    formatBytes(new Blob([log]).size)
  );
}

function closeChat() {
  const id = session.value.id;
  chatOpen.value = false;
  session.value = null;
  issue.value = aiError.value = "";
  invoke("end_analysis", { id }).catch((e) => {
    aiError.value = String(e);
  });
}

function openChat(data) {
  const { id, log } = data;
  session.value = {
    ...data,
    description: describeLog(log),
    chat: logChat(id, data),
    exportChat: () => invoke("export_analysis", { id }),
  };
  chatOpen.value = true;
}
async function resume(id) {
  if (busy.value) return;
  preparing.value = true;
  aiError.value = "";
  try {
    const saved = await invoke("resume_analysis", { id, locale: locale.value });
    openChat({ ...saved, restored: true });
  } catch (e) {
    aiError.value = String(e);
  } finally {
    preparing.value = false;
  }
}
async function analyze() {
  if (busy.value) return;
  const question = draft.value.issue.trim();
  const log = draft.value.log;
  if (!question || !log.trim()) return;
  const path = session.value?.path ?? completed.value.path;
  const request = {
    provider: provider.value.id,
    model: model.value,
    endpoint: provider.value.customEndpoint ? provider.value.endpoint : null,
    locale: locale.value,
    scope: draft.value.scope || "full",
    path,
    log,
    question,
  };
  const { enabled, history } = draft.value;
  preparing.value = true;
  aiError.value = "";
  try {
    const { id, preview } = await invoke("begin_analysis", { request });
    if (preview) {
      draft.value = preview;
      reviewedAgain.value = true;
      return;
    }
    sendDialog.value.close();
    issue.value = question;
    openChat({
      id,
      question,
      provider: provider.value,
      model: model.value,
      log,
      path,
      enabled,
      history,
      restored: session.value?.restored,
    });
  } catch (e) {
    aiError.value = String(e);
    sendDialog.value.close();
  } finally {
    preparing.value = false;
  }
}
async function reveal(path) {
  try {
    await invoke("show_location", { path });
  } catch (e) {
    error.value = String(e);
  }
}
</script>
<template>
  <HistoryDialog
    ref="historyDialog"
    @resume="resume"
    @deleted="refreshHistoryStatus"
  />
  <ChatWorkspace
    v-if="session"
    v-show="chatOpen"
    :key="session.id"
    :session="session"
    :chat="session.chat"
    :title="t('logcat.analysisTitle')"
    :back-label="
      imported ? t('logcat.backToImported') : t('logcat.backToCapture')
    "
    :export-chat="session.exportChat"
    @back="session.restored ? closeChat() : (chatOpen = false)"
    @busy="analyzing = $event"
    @new="review"
    @clear="closeChat"
  >
    <template #history
      ><button class="link" :disabled="busy" @click="historyDialog.open()">
        {{ t("logcat.history") }}
      </button></template
    >
    <template #context>
      <div class="context">
        <div>
          <span :title="session.path">{{ basename(session.path) }}</span>
          <p>{{ session.description }}</p>
        </div>
        <button class="secondary compact-btn" @click="openDialog(logDialog)">
          <Icon name="file" :size="14" />{{ t("logcat.viewLog") }}
        </button>
      </div>
    </template>
    <template #privacy
      >{{
        session.enabled
          ? t("logcat.chatPrivacyRedactionOn")
          : t("logcat.chatPrivacyRedactionOff")
      }}
      ·
      {{
        session.history
          ? t("logcat.chatPrivacyHistoryOn")
          : t("logcat.chatPrivacyHistoryOff")
      }}
      · {{ t("logcat.chatPrivacyFee") }}</template
    >
    <template #alert>
      <div v-if="aiError" class="notice error" role="alert">
        {{ aiError }}
        <button class="link" @click="emit('navigate', 'settings')">
          {{ t("logcat.openSettings") }}
        </button>
      </div>
    </template>
  </ChatWorkspace>
  <dialog ref="logDialog" class="send" tabindex="-1">
    <h2>{{ t("logcat.sentLogTitle") }}</h2>
    <textarea
      v-if="session"
      class="review-log"
      :value="session.log"
      rows="18"
      readonly
      spellcheck="false"
      :aria-label="t('logcat.sentLogAria')"
    ></textarea>
    <div class="buttons">
      <button class="secondary" @click="logDialog.close()">
        {{ t("common.close") }}
      </button>
    </div>
  </dialog>
  <template v-if="!chatOpen">
    <header>
      <div>
        <h1>{{ t("logcat.title") }}</h1>
        <p>
          {{
            imported
              ? t("logcat.subtitleImported")
              : t("logcat.subtitleDevice")
          }}
        </p>
      </div>
      <div class="row">
        <button class="link" :disabled="busy" @click="historyDialog.open()">
          {{ t("logcat.history") }}
        </button>
        <button
          v-if="imported"
          class="secondary"
          :disabled="busy"
          @click="imported = false"
        >
          <Icon name="device" :size="16" />{{ t("logcat.backToDevice") }}
        </button>
        <button v-else class="secondary" :disabled="busy" @click="importLog()">
          <Icon
            :name="importing ? 'refresh' : 'folder'"
            :class="{ spin: importing }"
            :size="16"
          />{{ importing ? t("logcat.importing") : t("logcat.importLog") }}
        </button>
      </div>
    </header>
    <p v-if="importError" class="notice error import-error" role="alert">
      {{ importError }}
    </p>
    <div
      v-if="aiError && !session && !completed"
      class="notice error import-error"
      role="alert"
    >
      {{ aiError }}
      <button
        class="link"
        :disabled="busy"
        @click="emit('navigate', 'settings')"
      >
        {{ t("logcat.openSettings") }}
      </button>
    </div>
    <section v-if="imported && completed" class="panel task imported">
      <button
        class="drop compact"
        :class="{ dragging }"
        :disabled="busy"
        @click="importLog(null, true)"
      >
        <Icon name="terminal" :size="36" />
        <span class="selected">
          <strong>{{ basename(completed.path) }}</strong>
          <span
            >{{ completed.lines.toLocaleString() }}
            {{ t("logcat.linesUnit") }} ·
            {{ formatBytes(completed.bytes) }}</span
          >
          <span class="path" :title="completed.path">{{ completed.path }}</span>
        </span>
        <span class="secondary"
          ><Icon name="folder" :size="16" />{{
            importing ? t("logcat.importing") : t("logcat.reselect")
          }}</span
        >
      </button>
      <div class="row file-note">
        <p>
          {{
            completed.masked
              ? t("logcat.maskedPreview")
              : t("logcat.unmaskedPreview")
          }}{{ t("logcat.reportDirHint") }}
        </p>
        <button class="link" @click="reveal(completed.path)">
          {{ t("logcat.openDir") }}
        </button>
      </div>
      <p v-if="error" class="notice error" role="alert">{{ error }}</p>
    </section>
    <section v-else class="panel task capture">
      <div class="row source">
        <h2><Icon name="device" />{{ t("logcat.deviceCapture") }}</h2>
        <button class="link" :disabled="busy" @click="manual = !manual">
          {{
            manual ? t("logcat.readFromApk") : t("logcat.enterPackageDirectly")
          }}
        </button>
      </div>
      <fieldset :disabled="busy">
        <button
          v-if="!manual"
          class="drop compact"
          :class="{ dragging }"
          @click="importLog(null, true)"
        >
          <DropArt compact />
          <span class="selected"
            ><strong>{{
              apk ? basename(apk) : t("logcat.dropApkOrLog")
            }}</strong>
            <span class="path" :title="apk">{{
              apk || t("logcat.supportedFormats")
            }}</span>
          </span>
          <span class="secondary"
            ><Icon name="folder" :size="16" />{{
              apk ? t("logcat.reselectFile") : t("logcat.selectFile")
            }}</span
          >
        </button>
        <div v-else>
          <label for="log-dir">{{ t("logcat.saveDirLabel") }}</label>
          <div class="picker">
            <input
              id="log-dir"
              v-model="directory"
              :placeholder="t('logcat.saveDirPlaceholder')"
            /><button class="secondary" @click="chooseDirectory">
              {{ t("common.browse") }}
            </button>
          </div>
        </div>
        <div class="pair field">
          <label
            >{{ t("logcat.packageNameLabel")
            }}<input
              v-model="packageName"
              :disabled="inspecting"
              :placeholder="
                inspecting
                  ? t('logcat.readingPackage')
                  : t('logcat.packagePlaceholder')
              "
              spellcheck="false"
          /></label>
          <div>
            <label for="log-device">{{ t("logcat.targetDeviceLabel") }}</label>
            <div class="picker">
              <select id="log-device" v-model="serial" :disabled="refreshBusy">
                <option value="" disabled>
                  {{
                    refreshBusy
                      ? t("logcat.findingDevices")
                      : t("logcat.selectDevicePlaceholder")
                  }}
                </option>
                <option
                  v-for="device in devices"
                  :key="device.serial"
                  :disabled="device.status !== 'device'"
                  :value="device.serial"
                >
                  {{ device.serial }} · {{ deviceStateLabel(device.status) }}
                </option>
              </select>
              <button
                class="secondary refresh"
                :title="t('logcat.refreshDevices')"
                :aria-label="t('logcat.refreshDevices')"
                :disabled="refreshBusy"
                @click="refreshDevices"
              >
                <Icon
                  name="refresh"
                  :class="{ spin: refreshBusy }"
                  :size="16"
                />
              </button>
            </div>
          </div>
        </div>
        <div
          v-if="serial && packageName.trim() && !inspecting"
          class="device-tools"
        >
          <button
            v-if="!manual && apk"
            class="secondary"
            :disabled="refreshBusy"
            @click="deviceAction('install')"
          >
            <Icon name="down" :size="14" />{{
              deviceTask === "install"
                ? t("logcat.installing")
                : t("logcat.installApk")
            }}
          </button>
          <button
            class="secondary"
            :disabled="refreshBusy"
            @click="deviceAction('launch')"
          >
            <Icon name="play" :size="13" />{{
              deviceTask === "launch"
                ? t("logcat.launching")
                : t("logcat.launchApp")
            }}
          </button>
          <button
            class="link uninstall"
            :disabled="refreshBusy"
            @click="deviceAction('uninstall')"
          >
            {{ t("logcat.uninstallApp") }}
          </button>
          <span v-if="deviceMessage" role="status" class="ready">{{
            deviceMessage
          }}</span>
        </div>
        <div v-if="deviceError || packageError" class="notice error">
          {{ deviceError || packageError }}
          <button class="link" @click="emit('navigate', 'environment')">
            {{ t("nav.environment") }} <Icon name="arrow" :size="14" />
          </button>
        </div>
      </fieldset>
      <div class="row submit capture-footer">
        <div v-if="!recording" class="capture-options">
          <div class="option-checks">
            <label class="consent" :class="{ muted: uidBlocked }"
              ><input
                type="checkbox"
                :checked="effectiveMultiProcess"
                :disabled="busy || uidBlocked"
                @change="multiProcess = $event.target.checked"
              />{{ t("logcat.multiProcess")
              }}<span
                v-if="serial && uidChecking"
                class="uid-tag checking"
                >{{ t("logcat.uidChecking") }}</span
              ><span
                v-else-if="uidSupported === true"
                class="uid-tag ok"
                >{{ t("logcat.uidSupported") }}</span
              ><span
                v-else-if="uidBlocked"
                class="uid-tag warn"
                >{{ t("logcat.uidUnsupported") }}</span
              ></label
            >
            <label class="consent"
              ><input
                type="checkbox"
                v-model="clear"
                :disabled="busy"
              />{{ t("logcat.clearBuffer") }}</label
            >
          </div>
          <p v-if="uidBlocked" class="scope-note warn">
            {{ t("logcat.uidUnsupportedNote") }}
          </p>
          <p v-else-if="effectiveMultiProcess" class="scope-note">
            {{ t("logcat.multiProcessNote") }}
          </p>
        </div>
        <span v-else class="ready"
          ><Icon name="refresh" class="spin" :size="16" />{{ phase }}</span
        >
        <button
          v-if="recording"
          class="primary stop"
          :disabled="stopping"
          @click="stop"
        >
          <Icon name="stop" :size="14" />{{
            stopping ? t("logcat.stopping") : t("logcat.stopCapture")
          }}
        </button>
        <button
          v-else
          class="primary"
          :disabled="!ready || busy"
          @click="start"
        >
          <Icon name="play" :size="14" />{{ t("logcat.startCapture") }}
        </button>
      </div>
      <p v-if="error" class="notice error" role="alert">{{ error }}</p>
      <div v-if="output" class="row output">
        <p>
          <b>{{ recording ? t("logcat.writing") : phase }}</b> ·
          {{ completed?.package || packageName }}<br />{{ output }}
        </p>
        <button class="link" @click="reveal(output)">
          <Icon name="folder" :size="15" />{{ t("logcat.openDir") }}
        </button>
      </div>
    </section>

    <section v-if="session || completed" class="panel task analysis">
      <div class="row analysis-head">
        <h2><Icon name="spark" :size="17" />{{ t("logcat.analysisTitle") }}</h2>
        <div class="model-picker-wrap">
          <template v-if="configuredList.length">
            <select
              v-model="selectedModelKey"
              class="model-select"
              :disabled="busy"
              :aria-label="t('logcat.selectModelAria')"
            >
              <option
                v-for="item in configuredList"
                :key="item.key"
                :value="item.key"
              >
                {{ modelOptionLabel(item) }}
              </option>
            </select>
            <button
              class="secondary icon-btn"
              :disabled="busy"
              :title="t('logcat.manageModels')"
              :aria-label="t('logcat.manageModels')"
              @click="emit('navigate', 'settings')"
            >
              <Icon name="settings" :size="15" />
            </button>
          </template>
          <button
            v-else
            class="secondary compact-btn"
            :disabled="busy"
            @click="emit('navigate', 'settings')"
          >
            <Icon name="settings" :size="14" />{{ t("logcat.configureModel") }}
          </button>
        </div>
      </div>

      <div v-if="session" class="active-session-bar">
        <div class="active-session-meta">
          <span class="session-dot"></span>
          <div>
            <strong>{{
              t("logcat.existingChat", { model: modelName(session.model) })
            }}</strong>
            <p>{{ session.provider.label }} · {{ session.description }}</p>
          </div>
        </div>
        <div class="active-session-actions">
          <button class="secondary compact-btn" :disabled="busy" @click="review">
            {{ t("logcat.newChat") }}
          </button>
          <button class="primary compact-btn" :disabled="busy" @click="chatOpen = true">
            {{ t("logcat.continueChat") }}<Icon name="arrow" :size="14" />
          </button>
        </div>
      </div>

      <template v-else-if="completed">
        <div class="summary-strip">
          <span v-if="summaryLoading" class="stat-pill muted">
            <Icon name="refresh" class="spin" :size="12" />{{
              t("logcat.summaryLoading")
            }}
          </span>
          <template v-else-if="logSummary">
            <span class="stat-pill neutral">
              {{
                t("logcat.summaryTotal", {
                  lines: logSummary.totalLines.toLocaleString(),
                  size: formatBytes(logSummary.bytes),
                })
              }}
            </span>
            <span
              v-if="logSummary.incidentLines > 0"
              class="stat-pill danger"
            >
              {{
                t("logcat.summaryIncidents", {
                  count: logSummary.incidentLines.toLocaleString(),
                })
              }}
            </span>
            <span
              v-if="logSummary.errorLines > 0"
              class="stat-pill warn"
            >
              {{
                t("logcat.summaryErrors", {
                  count: logSummary.errorLines.toLocaleString(),
                })
              }}
            </span>
            <span
              v-if="logSummary.warnLines > 0"
              class="stat-pill muted"
            >
              {{
                t("logcat.summaryWarns", {
                  count: logSummary.warnLines.toLocaleString(),
                })
              }}
            </span>
            <span
              v-if="!logSummary.incidentLines && !logSummary.errorLines"
              class="stat-pill ok"
            >
              <Icon name="check" :size="12" />{{ t("logcat.summaryClean") }}
            </span>
          </template>
          <span v-else class="stat-pill neutral">
            {{
              t("logcat.summaryTotal", {
                lines: (completed.lines || 0).toLocaleString(),
                size: formatBytes(completed.bytes || 0),
              })
            }}
          </span>
        </div>

        <div class="scope-block">
          <div class="row scope-row">
            <span class="block-label">{{ t("logcat.scopeLabel") }}</span>
            <div class="scope-seg" role="radiogroup" :aria-label="t('logcat.scopeLabel')">
              <button
                type="button"
                role="radio"
                :aria-checked="scope === 'errors'"
                :class="{ active: scope === 'errors' }"
                :disabled="busy || (!!logSummary && !hasErrorsOrIncidents)"
                :title="
                  logSummary && !hasErrorsOrIncidents
                    ? t('logcat.scopeHintErrorsEmpty')
                    : t('logcat.scopeHintErrors')
                "
                @click="chooseScope('errors')"
              >
                {{ t("logcat.scopeErrors") }}
                <span
                  v-if="hasErrorsOrIncidents"
                  class="seg-count"
                >{{
                  Math.max(
                    logSummary?.errorLines || 0,
                    logSummary?.incidentLines || 0,
                  ).toLocaleString()
                }}</span>
              </button>
              <button
                type="button"
                role="radio"
                :aria-checked="scope === 'filtered'"
                :class="{ active: scope === 'filtered' }"
                :disabled="busy || !filterAvailable"
                :title="
                  filterAvailable
                    ? t('logcat.scopeHintFiltered', {
                        count: filterState.total.toLocaleString(),
                      })
                    : t('logcat.scopeHintFilteredEmpty')
                "
                @click="chooseScope('filtered')"
              >
                {{ t("logcat.scopeFiltered") }}
                <span v-if="filterAvailable" class="seg-count">{{
                  filterState.total.toLocaleString()
                }}</span>
              </button>
              <button
                type="button"
                role="radio"
                :aria-checked="scope === 'full'"
                :class="{ active: scope === 'full' }"
                :disabled="busy || !completed?.lines"
                @click="chooseScope('full')"
              >
                {{ t("logcat.scopeFull") }}
              </button>
            </div>
          </div>
          <p class="scope-desc">{{ scopeHint }}</p>
        </div>

        <div class="presets-block">
          <span class="block-label">{{ t("logcat.presetsLabel") }}</span>
          <div class="preset-chips">
            <button
              v-for="preset in quickPresets"
              :key="preset.id"
              type="button"
              class="preset-chip"
              :class="{ active: issue.trim() === preset.prompt }"
              :disabled="busy || !completed?.lines"
              @click="applyPreset(preset)"
            >
              {{ preset.label }}
            </button>
          </div>
        </div>

        <div class="issue-block">
          <div class="row issue-head">
            <label for="issue">{{ t("logcat.issueLabel") }}</label>
            <span class="hint">{{ t("logcat.shortcutHint") }}</span>
          </div>
          <textarea
            id="issue"
            v-model="issue"
            maxlength="4000"
            rows="3"
            :disabled="analyzing || preparing"
            :placeholder="t('logcat.issuePlaceholder')"
            @keydown.meta.enter.prevent="canReview && review()"
            @keydown.ctrl.enter.prevent="canReview && review()"
          ></textarea>
        </div>

        <div class="row analysis-footer">
          <p class="footer-hint">
            {{
              !completed.lines
                ? t("logcat.emptyLogHint")
                : !issue.trim()
                  ? t("logcat.enterIssueHint")
                  : t("logcat.fullLogConfirmHint")
            }}
          </p>
          <button
            class="primary"
            :disabled="!canReview"
            @click="review"
          >
            <Icon
              :name="preparing ? 'refresh' : 'spark'"
              :class="{ spin: preparing }"
              :size="15"
            />
            {{
              preparing
                ? t("logcat.preparing")
                : t("logcat.previewAndAnalyze")
            }}
          </button>
        </div>
      </template>

      <div v-if="aiError" class="notice error" role="alert">
        {{ aiError }}
        <button
          class="link"
          :disabled="busy"
          @click="emit('navigate', 'settings')"
        >
          {{ t("logcat.openSettings") }}
        </button>
      </div>
    </section>
  </template>
  <dialog ref="clearDialog" tabindex="-1" :aria-label="t('logcat.clearDialogLabel')">
    <h2>{{ t("logcat.clearDialogTitle") }}</h2>
    <p>{{ t("logcat.clearDialogDesc") }}</p>
    <div class="buttons">
      <button class="secondary" @click="clearDialog.close()">
        {{ t("common.cancel") }}
      </button>
      <button class="primary stop" @click="start">
        {{ t("logcat.clearAndCapture") }}
      </button>
    </div>
  </dialog>
  <dialog
    ref="sendDialog"
    tabindex="-1"
    @cancel="preparing && $event.preventDefault()"
    class="send"
    :aria-label="t('logcat.sendDialogLabel')"
    @close="draft = null"
  >
    <template v-if="draft && provider">
      <div class="send-header">
        <div>
          <h2>{{ t("logcat.sendDialogHeader") }}</h2>
          <p class="send-target">
            <strong>{{ modelName(model) }}</strong> · {{ provider.label }}
            <span
              class="target-badge"
              :class="provider.isLocal ? 'local' : 'remote'"
              >{{
                provider.isLocal
                  ? t("logcat.localModelBadge")
                  : t("logcat.remoteModelBadge")
              }}</span
            >
          </p>
        </div>
      </div>
      <p class="endpoint-preview">
        <code>{{ provider.endpoint }}</code>
      </p>

      <div class="send-meta-grid">
        <div class="send-meta-cell">
          <span>{{ t("logcat.sendMetaScope") }}</span>
          <strong>{{ scopeLabel(draft.scope) }}</strong>
        </div>
        <div class="send-meta-cell">
          <span>{{ t("logcat.sendMetaLines") }}</span>
          <strong>{{
            draft.totalLines && draftLines < draft.totalLines
              ? t("logcat.sendLinesRatio", {
                  selected: draftLines.toLocaleString(),
                  total: draft.totalLines.toLocaleString(),
                })
              : t("logcat.sendLinesCount", {
                  selected: draftLines.toLocaleString(),
                })
          }}</strong>
        </div>
        <div class="send-meta-cell">
          <span>{{ t("logcat.sendMetaSize") }}</span>
          <strong>{{ formatBytes(draftBytes) }}</strong>
        </div>
        <div class="send-meta-cell">
          <span>{{ t("logcat.sendMetaTokens") }}</span>
          <strong :class="{ 'warn-text': draftNearLimit }">{{
            t("logcat.sendTokenApprox", {
              tokens: draftTokens.toLocaleString(),
            })
          }}</strong>
        </div>
      </div>

      <div class="send-pills">
        <span class="stat-pill" :class="draft.enabled ? 'ok' : 'danger'">
          {{
            draft.enabled
              ? t("logcat.pillRedactionOn")
              : t("logcat.pillRedactionOff")
          }}
        </span>
        <span class="stat-pill neutral">
          {{
            draft.history
              ? t("logcat.pillHistoryOn")
              : t("logcat.pillHistoryOff")
          }}
        </span>
        <span class="stat-pill muted">{{ t("logcat.pillNoApk") }}</span>
      </div>

      <p v-if="draftNearLimit" class="notice error">
        {{
          t("logcat.sendNearLimitWarn", {
            limit: provider.context_tokens.toLocaleString(),
          })
        }}
      </p>
      <p v-if="session" class="send-note">{{ t("logcat.reusePreviousLog") }}</p>
      <p class="notice" :class="{ error: !draft.enabled }">
        {{
          draft.enabled
            ? t("logcat.redactionOnNotice")
            : t("logcat.redactionOffNotice")
        }}{{
          draft.history
            ? t("logcat.historyOnNotice")
            : t("logcat.historyOffNotice")
        }}
      </p>
      <p v-if="reviewedAgain" class="notice">
        {{ t("logcat.reviewedAgainNotice") }}
      </p>
      <label
        >{{ t("logcat.issueLabel")
        }}<textarea
          :disabled="preparing"
          v-model="draft.issue"
          maxlength="4000"
          rows="2"
        ></textarea>
      </label>
      <div class="row edit-log-head">
        <label for="review-log-textarea">{{
          t("logcat.editableLogLabel")
        }}</label>
        <span class="hint">{{ t("logcat.editLogHint") }}</span>
      </div>
      <textarea
        id="review-log-textarea"
        class="review-log"
        :disabled="preparing"
        v-model="draft.log"
        rows="11"
        spellcheck="false"
      ></textarea>
      <p class="send-fee-note">{{ t("logcat.followupFeeNotice") }}</p>
      <div class="buttons">
        <button
          class="secondary"
          :disabled="preparing"
          @click="sendDialog.close()"
        >
          {{ t("common.cancel") }}
        </button>
        <button
          class="primary"
          :disabled="busy || !draft.issue.trim() || !draft.log.trim()"
          @click="analyze"
        >
          <Icon name="spark" :size="15" />{{ t("logcat.confirmSendAnalyze") }}
        </button>
      </div>
    </template>
  </dialog>
</template>
<style scoped>
.source {
  margin-bottom: 12px;
}
.file-note {
  margin-top: 12px;
}
.imported .drop > svg {
  width: 44px;
  height: 44px;
  color: var(--teal);
}
.capture label input:not([type="checkbox"]),
.picker,
textarea {
  margin-top: 8px;
}
.picker {
  gap: 7px;
}
.refresh {
  width: 38px;
  padding: 0;
}
textarea {
  width: 100%;
  min-width: 0;
  border: 1px solid var(--input-border);
  border-radius: 8px;
  background: var(--input-bg);
  color: inherit;
  font: inherit;
  font-size: 13px;
  font-weight: 400;
  display: block;
  padding: 10px 12px;
  line-height: 1.6;
  resize: vertical;
  margin-bottom: 12px;
}
textarea:focus {
  outline: 0;
  border-color: var(--accent);
  box-shadow: 0 0 0 3px var(--focus-shadow);
}
.device-tools { display:flex; align-items:center; gap:12px; margin-top:14px; flex-wrap:wrap; }
.device-tools .secondary { height:33px; padding:0 12px; }
.device-tools .uninstall { color:var(--error-ink); }
.capture-footer { margin-top: 18px; align-items: center; }
.capture-options { display: flex; flex-direction: column; gap: 6px; min-width: 0; }
.option-checks { display: flex; align-items: center; gap: 8px 20px; flex-wrap: wrap; }
.scope-note { font-size: 12px; }
.scope-note.warn { color: var(--warn-ink); }
.capture .consent.muted { color: var(--muted-2); cursor: not-allowed; }
.uid-tag {
  margin-left: 4px;
  padding: 1px 7px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 500;
  line-height: 1.5;
}
.uid-tag.checking { background: var(--soft); color: var(--muted); }
.uid-tag.ok { background: var(--success-bg); color: var(--success); }
.uid-tag.warn { background: var(--notice-bg); color: var(--warn-ink); }
.analysis-head { align-items: center; gap: 12px; }
.model-picker-wrap { display: flex; align-items: center; gap: 6px; min-width: 0; }
.model-select {
  height: 32px;
  max-width: 280px;
  padding: 0 28px 0 10px;
  font: inherit;
  font-size: 12.5px;
  color: var(--ink);
  background-color: var(--input-bg);
  border: 1px solid var(--input-border);
  border-radius: 8px;
}
.icon-btn {
  width: 32px;
  height: 32px;
  padding: 0;
  justify-content: center;
}
.compact-btn {
  height: 32px;
  padding: 0 12px;
  font-size: 13px;
}
.active-session-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 14px;
  flex-wrap: wrap;
  margin-top: 14px;
  padding: 12px 14px;
  border-radius: 10px;
  background: var(--surface-subtle);
  border: 1px solid var(--line);
}
.active-session-meta {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}
.session-dot {
  width: 8px;
  height: 8px;
  border-radius: 999px;
  background: var(--success);
  flex: none;
}
.active-session-meta strong {
  display: block;
  font-size: 13.5px;
  color: var(--ink-strong);
}
.active-session-meta p {
  font-size: 12px;
  color: var(--muted);
  margin-top: 2px;
}
.active-session-actions {
  display: flex;
  align-items: center;
  gap: 8px;
}
.summary-strip {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  margin-top: 14px;
  padding-bottom: 14px;
  border-bottom: 1px solid var(--line-soft);
}
.stat-pill {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 3px 9px;
  border-radius: 999px;
  font-size: 12px;
  font-weight: 500;
  font-variant-numeric: tabular-nums;
  line-height: 1.5;
}
.stat-pill.neutral {
  background: var(--surface-subtle);
  color: var(--ink-secondary);
  border: 1px solid var(--line);
}
.stat-pill.muted {
  background: var(--soft);
  color: var(--muted);
}
.stat-pill.ok {
  background: var(--success-bg);
  color: var(--success);
}
.stat-pill.warn {
  background: var(--notice-bg);
  color: var(--warn-ink);
  border: 1px solid var(--notice-border);
}
.stat-pill.danger {
  background: var(--incident-bg);
  color: var(--incident-ink);
}
.scope-block {
  margin-top: 14px;
}
.scope-row {
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
}
.block-label {
  font-size: 12.5px;
  font-weight: 600;
  color: var(--ink-secondary);
}
.scope-seg {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  padding: 3px;
  border-radius: 9px;
  background: var(--seg-bg);
  flex-wrap: wrap;
}
.scope-seg button {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 28px;
  padding: 0 11px;
  border: none;
  border-radius: 7px;
  background: transparent;
  color: var(--seg-ink);
  font-size: 12.5px;
  font-weight: 500;
  box-shadow: none;
  cursor: pointer;
}
.scope-seg button:hover:not(:disabled):not(.active) {
  color: var(--ink-strong);
}
.scope-seg button.active {
  background: var(--seg-active-bg);
  color: var(--seg-active-ink);
  box-shadow: var(--seg-active-shadow);
}
.scope-seg button:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}
.seg-count {
  padding: 0 5px;
  border-radius: 999px;
  font-size: 11px;
  font-variant-numeric: tabular-nums;
  background: var(--soft);
  color: var(--muted);
}
.scope-seg button.active .seg-count {
  background: var(--surface-subtle);
  color: var(--ink-secondary);
}
.scope-desc {
  margin-top: 7px;
  font-size: 12px;
  color: var(--muted);
}
.presets-block {
  margin-top: 14px;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.preset-chips {
  display: flex;
  align-items: center;
  gap: 7px;
  flex-wrap: wrap;
}
.preset-chip {
  height: 28px;
  padding: 0 11px;
  border-radius: 999px;
  border: 1px solid var(--btn-border);
  background: var(--btn-bg);
  color: var(--ink-secondary);
  font-size: 12px;
  font-weight: 500;
  box-shadow: none;
  cursor: pointer;
  transition: background-color 0.14s ease, border-color 0.14s ease, color 0.14s ease;
}
.preset-chip:hover:not(:disabled) {
  background: var(--btn-hover-bg);
  border-color: var(--btn-hover-border);
  color: var(--ink-strong);
}
.preset-chip.active {
  background: var(--primary-bg);
  border-color: var(--primary-border);
  color: var(--primary-ink);
}
.preset-chip:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}
.issue-block {
  margin-top: 14px;
}
.issue-head {
  align-items: baseline;
  margin-bottom: 0;
}
.issue-head label {
  margin-top: 0;
}
.issue-block textarea {
  margin-top: 7px;
  margin-bottom: 0;
}
.analysis-footer {
  margin-top: 14px;
  align-items: center;
  gap: 12px;
}
.footer-hint {
  font-size: 12px;
  color: var(--muted);
}
.capture .consent {
  margin: 0;
  color: var(--muted);
  font-weight: normal;
}
.output {
  border-top: 1px solid var(--line);
  margin-top: 16px;
  padding-top: 12px;
  gap: 14px;
}
.output p,
.analysis p {
  overflow-wrap: anywhere;
}
.output b {
  color: var(--ink-strong);
}
.stop {
  background: var(--danger-bg);
  border-color: var(--danger-border);
  color: #ffffff;
}
.stop:not(:disabled):hover {
  background: var(--danger-hover);
}
.notice,
.send label {
  margin-top: 12px;
}
.send {
  width: min(740px, 92vw);
  max-height: 90vh;
  overflow: auto;
}
.send-header h2 {
  margin: 0;
}
.send-target {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  margin-top: 6px;
  font-size: 13px;
  color: var(--ink-secondary);
}
.send-target strong {
  color: var(--ink-strong);
}
.target-badge {
  padding: 1px 8px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 500;
}
.target-badge.local {
  background: var(--success-bg);
  color: var(--success);
}
.target-badge.remote {
  background: var(--soft);
  color: var(--muted);
}
.endpoint-preview {
  margin-top: 4px;
  font-size: 12px;
  color: var(--muted);
  overflow-wrap: anywhere;
}
.send-meta-grid {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 8px;
  margin-top: 12px;
  padding: 10px 12px;
  border-radius: 10px;
  background: var(--surface-subtle);
  border: 1px solid var(--line);
}
.send-meta-cell {
  display: flex;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
}
.send-meta-cell span {
  font-size: 11px;
  color: var(--muted);
}
.send-meta-cell strong {
  font-size: 13px;
  color: var(--ink-strong);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.send-meta-cell strong.warn-text {
  color: var(--warn-ink);
}
.send-pills {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
  margin-top: 10px;
}
.send-note {
  margin-top: 10px;
  font-size: 12.5px;
  color: var(--muted);
}
.edit-log-head {
  align-items: baseline;
  margin-top: 12px;
}
.edit-log-head label {
  margin-top: 0;
}
.send .review-log {
  margin-top: 6px;
  margin-bottom: 8px;
}
.send-fee-note {
  font-size: 12px;
  color: var(--muted);
  margin: 4px 0 0;
}
@media (max-width: 620px) {
  .send-meta-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
.review-log {
  font-family: var(--font-mono);
  font-size: 12.5px;
  line-height: 1.65;
  font-variant-numeric: tabular-nums;
}
.context {
  display: flex;
  align-items: center;
  gap: 12px;
  min-width: 0;
  color: var(--muted);
  font-size: 13px;
}
.context > div {
  min-width: 0;
  text-align: right;
}
.context p {
  font-size: 12px;
  font-variant-numeric: tabular-nums;
  margin-top: 2px;
}
.context span {
  display: block;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
</style>
