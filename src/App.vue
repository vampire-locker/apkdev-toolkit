<script setup>
import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  reactive,
  ref,
  watch,
} from "vue";
import { Channel, invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open, save } from "@tauri-apps/plugin-dialog";
import { version as appVersion } from "../src-tauri/tauri.conf.json";
import { actions, sections, basename, formatTools, outputFor } from "./actions";
import { signingDescription } from "./alignment";
import { provideEnvironment } from "./environment";
import { useI18n } from "./i18n";
import { usePreferences } from "./preferences";
import { useTheme } from "./theme";
import Icon from "./Icon.vue";
import DropArt from "./DropArt.vue";
import ApkBrowser from "./ApkBrowser.vue";
import ApkDiff from "./ApkDiff.vue";
import Environment from "./Environment.vue";
import LogCapture from "./LogCapture.vue";
import LogFilter from "./LogFilter.vue";
import ModelSettings from "./ModelSettings.vue";
import JsonProfiles from "./JsonProfiles.vue";
import VerificationReport from "./VerificationReport.vue";
import ResultPanel from "./ResultPanel.vue";
import { apkInfo, signingInfo } from "./resultFields";
import { copyText } from "./clipboard";

const {
  active,
  theme,
  locale: localePref,
  sidebarCollapsed,
  logMultiProcess,
  direct,
  signing,
  preview,
  setPreview,
  clearPasswords,
} = usePreferences();
const { resolved: resolvedTheme } = useTheme(theme);
const { locale: resolvedLocale, t } = useI18n(localePref);
const env = provideEnvironment();
const settingsSection = ref("appearance");
const envStatus = env.status;
const envTitle = computed(() => {
  if (envStatus.value === "installing") return t("nav.envInstalling");
  if (envStatus.value === "ready") return t("nav.envReady");
  if (envStatus.value === "missing") return t("nav.envMissing");
  if (envStatus.value === "checking") return t("nav.envChecking");
  return "";
});
const showStorePass = ref(false);
const showKeyPass = ref(false);
const isMac = /Mac/i.test(navigator.platform || navigator.userAgent);
const macTitlebar = isTauri() && isMac;
const sidebarShortcut = isMac ? "⌘\\" : "Ctrl+\\";
const sidebarPeeking = ref(false);
let peekCloseTimer = null;
let suppressPeekUntil = 0;

function cancelPeekClose() {
  if (peekCloseTimer) {
    clearTimeout(peekCloseTimer);
    peekCloseTimer = null;
  }
}
function openPeek() {
  if (!sidebarCollapsed.value || Date.now() < suppressPeekUntil) return;
  cancelPeekClose();
  sidebarPeeking.value = true;
}
function schedulePeekClose() {
  if (!sidebarCollapsed.value) return;
  cancelPeekClose();
  peekCloseTimer = setTimeout(() => {
    sidebarPeeking.value = false;
  }, 180);
}
function toggleSidebar() {
  cancelPeekClose();
  const next = !sidebarCollapsed.value;
  sidebarCollapsed.value = next;
  sidebarPeeking.value = false;
  if (next) suppressPeekUntil = Date.now() + 260;
}
function onGlobalKeydown(event) {
  if (event.isComposing || event.altKey || event.shiftKey) return;
  const mod = isMac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
  if (mod && event.key === "\\") {
    event.preventDefault();
    toggleSidebar();
  }
}
watch(
  sidebarCollapsed,
  (collapsed) => {
    document
      .getElementById("app")
      ?.classList.toggle("sidebar-collapsed", collapsed);
  },
  { flush: "post" },
);
watch(
  () => signing.storePassword,
  (val) => {
    if (!val) showStorePass.value = false;
  },
);
watch(
  () => signing.keyPassword,
  (val) => {
    if (!val) showKeyPass.value = false;
  },
);
function clearSigningPasswords() {
  clearPasswords();
  showStorePass.value = false;
  showKeyPass.value = false;
}

const action = computed(() => actions.find((a) => a.id === active.value));
const signerProbe = ref(undefined);
const signingHint = computed(() =>
  active.value === "sign" && signerProbe.value !== undefined
    ? signingDescription(signerProbe.value, resolvedLocale.value)
    : "",
);
watch(
  active,
  async (id, _, onCleanup) => {
    signerProbe.value = undefined;
    if (id !== "sign") return;
    let current = true;
    onCleanup(() => {
      current = false;
    });
    // An unsuccessful capability probe should never block the actual signing task.
    try {
      const info = await invoke("signer_alignment");
      if (current) signerProbe.value = info;
    } catch {
      if (current) signerProbe.value = {};
    }
  },
  { immediate: true },
);

const isMerge = computed(() => active.value.endsWith("merge"));
const isReadOnlyTool = computed(() =>
  ["inspect", "verify"].includes(active.value),
);
const drawerOpen = ref(false);
const form = reactive(
  Object.fromEntries(actions.map((a) => [a.id, { input: "", output: "" }])),
);
const fields = computed(() => form[active.value]);
const blocked = computed(
  () =>
    action.value?.sign &&
    !direct.value &&
    (!preview.value || !!preview.value.error),
);
const running = ref(false);
const dragging = ref(false);
const status = ref("");
const error = ref("");
const lines = ref([]);
const logSource = ref("");
const filterKey = ref(0);
const filtered = ref(null);
const needle = ref("");
const emptyFilterState = () => ({
  active: false,
  keyword: "",
  tag: "",
  level: "",
  incidents: false,
  total: 0,
  loading: false,
});
const logFilterState = ref(emptyFilterState());
const displayed = computed(() => filtered.value ?? lines.value);
const incident =
  /\b(?:FATAL EXCEPTION|Fatal signal \d+|ANR|am_anr|am_crash|Input dispatching timed out|Caused by:)|\b(?:java|android|kotlin)\.[\w.]+(?:Exception|Error)\b/i;
const styledLog = computed(() => {
  const search = needle.value.toLowerCase();
  return displayed.value
    .join("\n")
    .split("\n")
    .map((text) => {
      const at = search ? text.toLowerCase().indexOf(search) : -1;
      return { text, at, incident: incident.test(text) };
    });
});
function changeFilter(rows, term) {
  const el = consoleEl.value;
  const follow = !logSource.value && el && atEnd(el);
  const reset = logSource.value || term !== needle.value || !rows?.length;
  filtered.value = rows;
  needle.value = term;
  if (el)
    nextTick(() => {
      if (follow) el.scrollTop = el.scrollHeight;
      else if (reset) el.scrollTop = 0;
    });
}
function clearLogView() {
  filtered.value = null;
  needle.value = "";
  logFilterState.value = emptyFilterState();
  filterKey.value++;
}

let cachedLog;
const logByName = ref(false);
const logCapture = ref();
const apkDiff = ref();
const importedLog = ref(false);
const chatOpen = ref(false);
watch(chatOpen, clearLogView);
const result = ref("");
const report = ref(null);
const rawInfo = ref(null);
const info = computed(() => {
  if (!rawInfo.value) return null;
  if (rawInfo.value.kind === "inspect") {
    return apkInfo(rawInfo.value.data, rawInfo.value.input, resolvedLocale.value);
  }
  return signingInfo(rawInfo.value.data, resolvedLocale.value);
});
const infoPanel = ref();
const environmentError = ref(false);
const statusLabel = computed(() =>
  status.value ? t("status." + status.value) : "",
);
const isFailedStatus = computed(() =>
  ["failed", "incomplete", "signInvalid", "interrupted"].includes(status.value),
);
const isDoneStatus = computed(() =>
  ["done", "checked"].includes(status.value),
);
const isCustomWorkspace = computed(() =>
  ["logcat", "browse", "diff"].includes(active.value),
);
const heroEmpty = computed(
  () =>
    !!action.value &&
    !isCustomWorkspace.value &&
    !action.value.sign &&
    !fields.value.input &&
    !info.value &&
    !report.value &&
    !error.value &&
    !running.value,
);
const latestLogLine = computed(() => {
  for (let i = lines.value.length - 1; i >= 0; i--) {
    const trimmed = lines.value[i]?.trim();
    if (trimmed) return trimmed;
  }
  return "";
});
const nextTask = computed(() => {
  if (!result.value) return null;
  if (active.value === "align")
    return { id: "sign", label: t("workspace.nextSign") };
  if (["build", "sign"].includes(active.value))
    return { id: "verify", label: t("workspace.nextVerify") };
  return null;
});
const consoleEl = ref();
const logDialog = ref();
const logExpanded = ref(false);
const logSlot = ref();
const ruleDialog = ref();
const copied = ref(false);
const apkFilters = [{ name: "APK", extensions: ["apk"] }];
const inputHint = computed(() =>
  !action.value.project
    ? t("workspace.hintApk")
    : active.value === "merge"
      ? t("workspace.hintMerge")
      : t("workspace.hintProject"),
);
const actionLabel = computed(() =>
  action.value ? t("actions." + action.value.id + ".label") : "",
);
const actionDesc = computed(() =>
  action.value ? t("actions." + action.value.id + ".desc") : "",
);
const actionSubmit = computed(() =>
  action.value ? t("actions." + action.value.id + ".submit") : "",
);
const actionTools = computed(() =>
  formatTools(action.value?.tools || "", resolvedLocale.value),
);

function resetRun() {
  clearLogView();
  status.value = "";
  error.value = "";
  result.value = "";
  report.value = null;
  rawInfo.value = null;
  environmentError.value = false;
  lines.value = [];
}
function toggleSigning() {
  direct.value = !direct.value;
  setPreview(null);
  error.value = "";
}
function navigate(id, section = null) {
  if (running.value) return;
  if (id === "settings" && section) settingsSection.value = section;
  if (active.value === id) return;
  if (logExpanded.value) toggleLogs();
  if (active.value === "logcat")
    cachedLog = { lines: lines.value, status: status.value };
  resetRun();
  if (id === "logcat" && cachedLog) {
    lines.value = cachedLog.lines;
    status.value = cachedLog.status;
    cachedLog = null;
  }
  if (!actions.find((item) => item.id === id)?.sign) preview.value = null;
  active.value = id;
  drawerOpen.value = false;
  dragging.value = false;
  if (sidebarPeeking.value) {
    cancelPeekClose();
    sidebarPeeking.value = false;
  }
  const scroller =
    document.querySelector(".stage-scroll") || document.querySelector("main");
  if (scroller) scroller.scrollTop = 0;
}
function continueWith(id, path) {
  navigate(id);
  setInput(path);
}
function setInput(path) {
  if (!path || running.value || !action.value) return;
  if (active.value === "logcat" && !/\.apk$/i.test(path)) {
    logCapture.value?.importLog(path);
    return;
  }
  resetRun();
  if (active.value === "logcat") {
    importedLog.value = false;
    chatOpen.value = false;
    logByName.value = false;
  }
  fields.value.input = path;
  fields.value.output = outputFor(action.value, path);
  if (isReadOnlyTool.value && isTauri()) {
    nextTick(() => submit());
  }
}
async function choose(kind) {
  if (!isTauri()) {
    error.value = t("workspace.desktopOnlyFileError");
    return;
  }
  try {
    if (kind === "input") {
      const directory = !!action.value.project;
      setInput(
        await open({
          directory,
          multiple: false,
          filters: directory ? undefined : apkFilters,
        }),
      );
    } else if (kind === "output") {
      const options = { defaultPath: fields.value.output || undefined };
      const path = action.value.folder
        ? await open({
            directory: true,
            title: t("workspace.selectParentTitle"),
          })
        : await save({ ...options, filters: apkFilters });
      if (!path) return;
      const name =
        basename(fields.value.output) || (isMerge.value ? "merged" : "decoded");
      fields.value.output = action.value.folder
        ? path.replace(/[\\/]$/, "") + (path.includes("\\") ? "\\" : "/") + name
        : path;
    } else {
      const filters = [
        { name: "Keystore", extensions: ["jks", "keystore", "p12", "pfx"] },
      ];
      const path = await open({ filters });
      if (path) signing[kind] = path;
    }
  } catch (e) {
    error.value = String(e);
  }
}
function atEnd(el) {
  return el.scrollHeight - el.scrollTop - el.clientHeight < 24;
}
async function toggleLogs() {
  if (active.value !== "logcat" && !logExpanded.value && !drawerOpen.value) {
    drawerOpen.value = true;
    await nextTick();
  }
  const el = consoleEl.value;
  const follow = el ? atEnd(el) : true;
  const top = el ? el.scrollTop : 0;
  if (logExpanded.value) logDialog.value.close();
  logExpanded.value = !logExpanded.value;
  await nextTick();
  if (logExpanded.value) {
    logDialog.value.showModal();
    logDialog.value.focus({ preventScroll: true });
  }
  if (consoleEl.value)
    consoleEl.value.scrollTop = follow ? consoleEl.value.scrollHeight : top;
}
function append(text) {
  const el = consoleEl.value;
  const filePreview = active.value === "logcat" && importedLog.value;
  const follow = el && !filePreview && atEnd(el);
  if (el && filePreview) el.scrollTop = 0;
  if (Array.isArray(text)) lines.value.push(...text);
  else lines.value.push(text);
  // Preserve commands even if a verbose tool pushes older output out of view.
  if (lines.value.length > 2000) {
    const older = lines.value.splice(0, lines.value.length - 1900);
    const commands = older.filter((line) =>
      /^\[(命令|检测|内置合并，等效命令|CMD|CHECK|Built-in merge, equivalent)\]/.test(
        line,
      ),
    );
    lines.value.unshift(...commands.slice(-50));
  }
  if (follow)
    nextTick(() => {
      el.scrollTop = el.scrollHeight;
    });
}
async function submit() {
  if (running.value || blocked.value) return;
  resetRun();
  if (!fields.value.input) {
    error.value = t("workspace.selectInputFirst", {
      target: action.value.project
        ? t("workspace.inputProject")
        : t("workspace.inputApk"),
    });
    return;
  }
  if (action.value.suffix && !fields.value.output.trim()) {
    error.value = t("workspace.fillOutputPath");
    return;
  }
  if (
    action.value.sign &&
    direct.value &&
    (!signing.keystore || !signing.alias.trim() || !signing.storePassword)
  ) {
    error.value = t("workspace.fillKeystoreFields");
    return;
  }
  const request = { ...fields.value, action: active.value };
  if (action.value.sign) {
    request.signing = { ...signing };
    if (!direct.value) {
      const { keystore, alias, storeEnv, keyEnv } = preview.value;
      if (!signing.storePassword && !storeEnv) {
        error.value = t("workspace.enterStorePass");
        return;
      }
      if (!signing.keyPassword && keyEnv === false) {
        error.value = t("workspace.enterKeyPass");
        return;
      }
      Object.assign(request.signing, {
        config: signing.config.trim(),
        keystore: "",
        expected: { keystore, alias },
      });
    }
  }
  running.value = true;
  status.value = "running";
  if (!isReadOnlyTool.value) drawerOpen.value = true;
  try {
    const onLog = new Channel();
    onLog.onmessage = append;
    const response = await invoke("run_task", { request, onLog });
    if (response === null) {
      status.value = "canceled";
      append(t("workspace.canceledUnchanged"));
    } else if (request.action === "inspect") {
      rawInfo.value = { kind: "inspect", data: response, input: request.input };
      status.value = "done";
    } else if (request.action === "sign" || request.action === "release") {
      result.value = response.output;
      rawInfo.value = { kind: "sign", data: response };
      status.value = info.value.passed ? "done" : "signInvalid";
    } else if (request.action === "verify") {
      report.value = response;
      const incomplete = [
        response.alignment,
        response.nativeElf,
        response.signature,
      ]
        .filter(Boolean)
        .some((item) => ["unavailable", "error"].includes(item.status));
      status.value = incomplete ? "incomplete" : "checked";
    } else {
      result.value = response;
      if (action.value.folder) fields.value.output = response;
      status.value = "done";
    }
  } catch (e) {
    status.value = "failed";
    environmentError.value = e?.environment === true;
    if (environmentError.value) env.markMissing({ refreshOnVisit: true });
    error.value = e?.message || String(e);
    append(error.value);
    drawerOpen.value = true;
  } finally {
    running.value = false;
    if (info.value && !logExpanded.value) {
      nextTick(() => infoPanel.value?.scrollIntoView({ block: "nearest" }));
    }
  }
}
async function copyLogs() {
  try {
    await copyText(displayed.value.join("\n"));
    copied.value = true;
    setTimeout(() => {
      copied.value = false;
    }, 1500);
  } catch {
    error.value = t("workspace.copyLogsFailed");
  }
}
async function showOutput() {
  try {
    await invoke("show_location", { path: result.value });
  } catch (e) {
    error.value = String(e);
  }
}
let stopDrop;
const closeDialog = ref();
const closeKeepBtn = ref();
const closePrompt = reactive({ tasks: [], exitApp: false });
let stopCloseListen;

function openClosePrompt(payload) {
  closePrompt.tasks = Array.isArray(payload?.tasks) ? payload.tasks : [];
  closePrompt.exitApp = Boolean(payload?.exitApp);
  if (!closeDialog.value?.open) {
    closeDialog.value?.showModal();
  }
  nextTick(() => closeKeepBtn.value?.focus({ preventScroll: true }));
}

async function confirmForceClose() {
  closeDialog.value?.close();
  try {
    await invoke("confirm_close_app", { exitApp: closePrompt.exitApp });
  } catch {
    /* ignore */
  }
}

onMounted(async () => {
  const root = document.getElementById("app");
  if (macTitlebar) root?.classList.add("mac-titlebar");
  root?.classList.toggle("sidebar-collapsed", sidebarCollapsed.value);
  window.addEventListener("keydown", onGlobalKeydown);
  if (!isTauri()) return;
  requestAnimationFrame(() => {
    requestAnimationFrame(() => {
      invoke("show_main_window").catch(() => {});
    });
  });
  void env.refresh();
  stopCloseListen = await listen("apkdev:confirm-close", ({ payload }) => {
    openClosePrompt(payload);
  });
  stopDrop = await getCurrentWebview().onDragDropEvent(({ payload }) => {
    if (
      !action.value ||
      (active.value === "logcat" && chatOpen.value) ||
      running.value ||
      document.querySelector("dialog[open]")
    )
      return;
    dragging.value = ["enter", "over"].includes(payload.type);
    if (payload.type === "drop") {
      if (active.value === "diff") {
        apkDiff.value?.acceptDrop(payload.paths);
      } else if (payload.paths.length === 1) {
        setInput(payload.paths[0]);
      } else {
        error.value = t("workspace.onlyOneItemError");
      }
    }
  });
});
onBeforeUnmount(() => {
  cancelPeekClose();
  window.removeEventListener("keydown", onGlobalKeydown);
  stopCloseListen?.();
  stopDrop?.();
});
</script>

<template>
  <div
    v-if="sidebarCollapsed && !sidebarPeeking"
    class="sidebar-edge-zone"
    aria-hidden="true"
    @mouseenter="openPeek"
  ></div>
  <aside
    :class="{ peeking: sidebarCollapsed && sidebarPeeking }"
    :aria-hidden="(sidebarCollapsed && !sidebarPeeking) || undefined"
    :inert="(sidebarCollapsed && !sidebarPeeking) || undefined"
    @mouseenter="openPeek"
    @mouseleave="schedulePeekClose"
  >
    <div v-if="macTitlebar && !sidebarCollapsed" class="aside-bar" data-tauri-drag-region>
      <button
        type="button"
        class="sidebar-toggle"
        :title="`${t('nav.hideSidebar')} (${sidebarShortcut})`"
        :aria-label="t('nav.hideSidebar')"
        @click="toggleSidebar"
      >
        <Icon name="sidebar" :size="16" />
      </button>
    </div>
    <div class="brand" :data-tauri-drag-region="macTitlebar && !sidebarCollapsed ? '' : undefined">
      <img src="./mark.svg" alt="" width="30" height="30" />
      <div class="brand-label">APKDev<small>v{{ appVersion }}</small></div>
      <button
        v-if="!macTitlebar && !sidebarCollapsed"
        type="button"
        class="sidebar-toggle"
        :title="`${t('nav.hideSidebar')} (${sidebarShortcut})`"
        :aria-label="t('nav.hideSidebar')"
        @click="toggleSidebar"
      >
        <Icon name="sidebar" :size="16" />
      </button>
    </div>
    <nav :aria-label="t('nav.toolsLabel')">
      <section v-for="section in sections" :key="section.name">
        <h3>{{ t(section.nameKey) }}</h3>
        <button
          v-for="item in section.items"
          :key="item.id"
          :class="{ active: active === item.id }"
          :disabled="running"
          :aria-current="active === item.id ? 'page' : undefined"
          @click="navigate(item.id)"
        >
          <Icon :name="item.icon" />{{ t('actions.' + item.id + '.label') }}
        </button>
      </section>
    </nav>
    <div class="foot">
      <button
        :class="{ active: active === 'settings' }"
        :disabled="running"
        @click="navigate('settings')"
      >
        <Icon name="settings" />{{ t('nav.settings') }}
      </button>
      <button
        :class="{ active: active === 'environment' }"
        :disabled="running"
        @click="navigate('environment')"
      >
        <Icon name="tools" />{{ t('nav.environment') }}
        <span
          v-if="envStatus"
          class="env-dot"
          :class="envStatus"
          :title="envTitle"
        ></span>
      </button>
    </div>
  </aside>
  <dialog
    id="full-logs"
    ref="logDialog"
    class="log-dialog"
    tabindex="-1"
    :aria-label="t('workspace.execLog')"
    @cancel.prevent="toggleLogs"
  ></dialog>
  <main>
    <div v-if="macTitlebar" class="drag-strip" data-tauri-drag-region></div>
    <button
      v-if="sidebarCollapsed"
      type="button"
      class="sidebar-restore"
      :class="{ active: sidebarPeeking }"
      :title="`${t('nav.showSidebar')} (${sidebarShortcut})`"
      :aria-label="t('nav.showSidebar')"
      @mouseenter="openPeek"
      @mouseleave="schedulePeekClose"
      @click="toggleSidebar"
    >
      <Icon name="sidebar" :size="16" />
    </button>
    <div class="stage-scroll">
    <div
      class="workspace"
      :class="{
        'is-logcat': active === 'logcat' && !chatOpen,
      }"
    >
      <KeepAlive>
        <LogCapture
          v-if="active === 'logcat'"
          ref="logCapture"
          v-model:imported="importedLog"
          v-model:manual="logByName"
          v-model:chat-open="chatOpen"
          v-model:multi-process="logMultiProcess"
          :apk="fields.input"
          :dragging="dragging"
          :filter-state="logFilterState"
          @navigate="navigate($event, $event === 'settings' ? 'models' : null)"
          @apk-selected="setInput"
          @source="logSource = $event"
          @busy="running = $event"
          @line="append"
          @reset="resetRun"
          @status="status = $event"
        />
        <ApkBrowser
          v-else-if="active === 'browse'"
          :apk="fields.input"
          :dragging="dragging"
          @apk-selected="setInput"
          @busy="running = $event"
        />
        <ApkDiff
          v-else-if="active === 'diff'"
          ref="apkDiff"
          :dragging="dragging"
          @busy="running = $event"
          @navigate="navigate"
        />
        <Environment
          v-else-if="active === 'environment'"
          @navigate="navigate"
        />
      </KeepAlive>
      <ModelSettings
        v-if="active === 'settings'"
        v-model:section="settingsSection"
        v-model:theme="theme"
        v-model:locale="localePref"
        :resolved-theme="resolvedTheme"
        :resolved-locale="resolvedLocale"
        @busy="running = $event"
        @back="navigate('logcat')"
      />
      <template v-else-if="action && !isCustomWorkspace">
        <header>
          <div>
            <h1>{{ actionLabel }}</h1>
            <p>{{ signingHint || actionDesc }}</p>
          </div>
          <button v-if="isMerge" class="link" @click="ruleDialog.showModal()">
            <Icon name="help" :size="15" />{{ t('workspace.mergeRules') }}
          </button>
        </header>

        <div v-if="heroEmpty" class="hero-stage">
          <button
            type="button"
            class="hero-drop"
            :class="{ dragging }"
            :disabled="running"
            @click="choose('input')"
          >
            <DropArt :project="action.project" :merge="isMerge" />
            <span class="hero-copy">
              <strong>{{
                dragging
                  ? t("workspace.releaseToSelect")
                  : action.project
                    ? t("workspace.dropProject")
                    : t("workspace.dropApk")
              }}</strong>
              <span>{{ inputHint }}</span>
            </span>
            <span class="primary hero-cta">
              <Icon name="folder" :size="15" />{{
                action.project ? t("workspace.chooseFolder") : t("workspace.chooseFile")
              }}
            </span>
          </button>
          <p class="hero-meta">
            <Icon :name="actionTools ? 'tools' : 'verify'" :size="14" />
            <span>{{
              actionTools
                ? t("workspace.heroNeedsTools", { tools: actionTools })
                : t("workspace.heroBuiltin")
            }}</span>
          </p>
        </div>

        <form
          v-else
          class="panel studio-card"
          @submit.prevent="submit"
        >
          <fieldset :disabled="running">
            <div v-if="fields.input" class="file-bar" :class="{ dragging }">
              <button
                type="button"
                class="file-trigger"
                @click="choose('input')"
              >
                <DropArt :project="action.project" :merge="isMerge" compact />
                <span class="selected">
                  <strong>{{ basename(fields.input) }}</strong>
                  <span class="path" :title="fields.input">{{
                    fields.input
                  }}</span>
                </span>
              </button>
              <div class="file-actions">
                <button
                  type="button"
                  class="secondary compact-btn"
                  @click="choose('input')"
                >
                  {{ t('common.change') }}
                </button>
                <button
                  v-if="isReadOnlyTool"
                  class="primary compact-btn"
                  type="submit"
                  :disabled="blocked"
                >
                  <Icon
                    v-if="running"
                    name="refresh"
                    class="spin"
                    :size="14"
                  />
                  {{
                    running
                      ? t("workspace.processing")
                      : info || report
                        ? active === "inspect"
                          ? t("workspace.reInspect")
                          : t("workspace.reVerify")
                        : actionSubmit
                  }}
                  <Icon v-if="!running" name="arrow" :size="14" />
                </button>
              </div>
            </div>

            <button
              v-else
              type="button"
              class="drop inline-drop"
              :class="{ dragging }"
              @click="choose('input')"
            >
              <DropArt :project="action.project" :merge="isMerge" compact />
              <span class="selected">
                <strong>{{
                  dragging
                    ? t("workspace.releaseToSelect")
                    : action.project
                      ? t("workspace.dropProject")
                      : t("workspace.dropApk")
                }}</strong>
                <span>{{ inputHint }}</span>
              </span>
              <span class="secondary compact-btn"
                ><Icon name="folder" :size="15" />{{
                  action.project ? t("workspace.chooseFolder") : t("workspace.chooseFile")
                }}</span
              >
            </button>

            <div v-if="action.suffix || action.sign" class="card-body">
              <div v-if="action.suffix" class="field first-field">
                <label for="output">{{
                  action.folder ? t("workspace.outputDir") : t("workspace.outputFile")
                }}</label>
                <div class="picker">
                  <input
                    id="output"
                    v-model="fields.output"
                    :placeholder="
                      fields.input
                        ? t('workspace.outputPlaceholderFilled')
                        : t('workspace.outputPlaceholderEmpty')
                    "
                    spellcheck="false"
                  />
                  <button
                    type="button"
                    class="secondary"
                    :title="
                      action.folder
                        ? t('workspace.browseParentTitle')
                        : t('workspace.saveAsTitle')
                    "
                    @click="choose('output')"
                  >
                    <Icon name="folder" :size="15" />{{ t('common.browse') }}
                  </button>
                </div>
              </div>

              <div v-if="action.sign" class="signing-box">
                <div class="row">
                  <div class="signing-label">
                    <label>{{ t('workspace.signingSettings') }}</label>
                    <span class="hint">{{ t('workspace.passwordsTransient') }}</span>
                    <button
                      v-if="signing.storePassword || signing.keyPassword"
                      type="button"
                      class="link"
                      @click="clearSigningPasswords"
                    >
                      {{ t('workspace.clearPasswords') }}
                    </button>
                  </div>
                  <button class="link" type="button" @click="toggleSigning">
                    {{
                      direct
                        ? t("workspace.useJsonConfig")
                        : t("workspace.useDirectKeystore")
                    }}
                  </button>
                </div>
                <div v-if="direct" class="pair">
                  <div class="picker">
                    <input
                      v-model="signing.keystore"
                      :aria-label="t('workspace.keystorePathLabel')"
                      :placeholder="t('workspace.keystorePlaceholder')"
                    />
                    <button
                      type="button"
                      class="secondary"
                      @click="choose('keystore')"
                    >
                      <Icon name="folder" :size="15" />{{ t('common.choose') }}
                    </button>
                  </div>
                  <input
                    v-model="signing.alias"
                    :aria-label="t('workspace.aliasLabel')"
                    :placeholder="t('workspace.aliasPlaceholder')"
                  />
                </div>
                <JsonProfiles
                  v-else
                  v-model:config="signing.config"
                  v-model:name="signing.profile"
                  @selection="setPreview"
                  @refresh="clearSigningPasswords"
                />
                <div class="pair">
                  <div class="secret">
                    <input
                      v-model="signing.storePassword"
                      :type="showStorePass ? 'text' : 'password'"
                      autocomplete="off"
                      :aria-label="t('workspace.storePassLabel')"
                      :placeholder="
                        preview?.storeEnv
                          ? t('workspace.storePassEnvPlaceholder')
                          : t('workspace.storePassPlaceholder')
                      "
                    />
                    <button
                      type="button"
                      class="eye-btn"
                      :disabled="!signing.storePassword"
                      :aria-label="
                        showStorePass
                          ? t('workspace.hideStorePass')
                          : t('workspace.showStorePass')
                      "
                      :title="
                        showStorePass
                          ? t('workspace.hideStorePass')
                          : t('workspace.showStorePass')
                      "
                      @click="showStorePass = !showStorePass"
                    >
                      <Icon :name="showStorePass ? 'eye' : 'hidden'" :size="15" />
                    </button>
                  </div>
                  <div class="secret">
                    <input
                      v-model="signing.keyPassword"
                      :type="showKeyPass ? 'text' : 'password'"
                      autocomplete="off"
                      :aria-label="t('workspace.keyPassLabel')"
                      :placeholder="
                        preview?.keyEnv
                          ? t('workspace.keyPassEnvPlaceholder')
                          : preview?.keyEnv === false
                            ? t('workspace.keyPassEnvMissingPlaceholder')
                            : t('workspace.keyPassPlaceholder')
                      "
                    />
                    <button
                      type="button"
                      class="eye-btn"
                      :disabled="!signing.keyPassword"
                      :aria-label="
                        showKeyPass
                          ? t('workspace.hideKeyPass')
                          : t('workspace.showKeyPass')
                      "
                      :title="
                        showKeyPass
                          ? t('workspace.hideKeyPass')
                          : t('workspace.showKeyPass')
                      "
                      @click="showKeyPass = !showKeyPass"
                    >
                      <Icon :name="showKeyPass ? 'eye' : 'hidden'" :size="15" />
                    </button>
                  </div>
                </div>
              </div>

              <div class="row submit">
                <span class="hint"
                  ><Icon :name="actionTools ? 'tools' : 'verify'" :size="15" />{{
                    actionTools
                      ? t("workspace.needsTools", { tools: actionTools })
                      : t("workspace.builtin")
                  }}</span
                >
                <button class="primary" type="submit" :disabled="blocked">
                  <Icon
                    v-if="running"
                    name="refresh"
                    class="spin"
                    :size="15"
                  />{{ running ? t("workspace.processing") : actionSubmit }}
                  <Icon v-if="!running" name="arrow" :size="15" />
                </button>
              </div>
            </div>
          </fieldset>
        </form>
        <div v-if="error" class="notice error" role="alert">
          <span>{{ error }}</span>
          <button
            v-if="environmentError"
            class="link"
            @click="navigate('environment')"
          >
            {{ t('workspace.checkEnvironment') }} <Icon name="arrow" :size="14" />
          </button>
        </div>
        <div v-if="info" ref="infoPanel">
          <ResultPanel :info="info">
            <button v-if="active === 'inspect'" type="button" class="link" @click="continueWith('browse', fields.input)">
              <Icon name="archive" :size="15"/>{{ t('workspace.browseApk') }}
            </button>
            <button v-if="active === 'inspect'" type="button" class="link" @click="continueWith('logcat', fields.input)">
              <Icon name="device" :size="15"/>{{ t('workspace.captureLog') }}
            </button>
          </ResultPanel>
        </div>
        <VerificationReport
          v-if="report"
          :report="report"
          @next="continueWith($event, fields.input)"
          @environment="navigate('environment')"
        />
      </template>

      <template v-if="active === 'logcat' && !chatOpen">
        <p v-if="error" role="alert" class="notice error logcat-error">{{ error }}</p>
        <div ref="logSlot" class="logs-slot logcat-slot">
          <Teleport to="#full-logs" :disabled="!logExpanded">
            <section class="panel logs">
              <div class="row loghead">
                <h2><Icon name="terminal" :size="17" />{{ importedLog ? t('workspace.logPreview') : t('workspace.liveLog') }}</h2>
                <span
                  v-if="statusLabel"
                  role="status"
                  class="status"
                  :class="{ failed: isFailedStatus }"
                  >{{ statusLabel }}</span
                >
                <div class="logbuttons">
                  <button
                    class="link expand-log"
                    :title="logExpanded ? t('workspace.restoreLogTitle') : t('workspace.expandLogTitle')"
                    :aria-expanded="logExpanded"
                    @click="toggleLogs"
                  >
                    <Icon
                      :name="logExpanded ? 'shrink' : 'expand'"
                      :size="15"
                    />{{ logExpanded ? t("workspace.restoreLog") : t("workspace.expandLog") }}
                  </button>
                  <button
                    :disabled="!displayed.length"
                    :title="copied ? t('common.copied') : filtered ? t('workspace.copyPageMatched') : t('workspace.copyLogLabel')"
                    :aria-label="t('workspace.copyLogLabel')"
                    @click="copyLogs"
                  >
                    <Icon :name="copied ? 'check' : 'copy'" :size="15" />
                  </button>
                  <button
                    :disabled="!lines.length || running"
                    :title="t('workspace.clearLogTitle')"
                    :aria-label="t('workspace.clearLogTitle')"
                    @click="lines = []; clearLogView()"
                  >
                    <Icon name="trash" :size="15" />
                  </button>
                </div>
              </div>
              <LogFilter :key="filterKey"
                :source="logSource" :lines="lines" @change="changeFilter" @state="logFilterState = $event" />
              <div ref="consoleEl" class="console" tabindex="0">
                <pre v-if="displayed.length"><template
                  v-for="(row, i) in styledLog" :key="i"
                ><span :class="{ incident: row.incident }"><template
                  v-if="row.at >= 0"
                >{{ row.text.slice(0, row.at) }}<mark>{{ row.text.slice(row.at, row.at + needle.length) }}</mark>{{ row.text.slice(row.at + needle.length) }}</template><template
                  v-else
                >{{ row.text }}</template></span>{{ i + 1 < styledLog.length ? '\n' : '' }}</template></pre>
                <p v-else-if="filtered" class="empty-console">{{ t('workspace.noMatchedLogs') }}</p>
                <p v-else class="empty-console">
                  <Icon name="terminal" :size="15" />
                  <span>{{ importedLog ? t("workspace.previewCleared") : t("workspace.logcatEmpty") }}</span>
                </p>
              </div>
            </section>
          </Teleport>
        </div>
      </template>
    </div>
    </div>

    <div
      v-if="action && !isCustomWorkspace"
      class="drawer-shell"
      :class="{ open: drawerOpen }"
    >
      <div v-if="!drawerOpen" class="drawer-bar">
        <button
          type="button"
          class="drawer-summary"
          @click="drawerOpen = true"
        >
          <span
            class="drawer-dot"
            :class="{
              active: running,
              failed: isFailedStatus,
              done: isDoneStatus,
            }"
          ></span>
          <Icon name="terminal" :size="14" />
          <strong>{{ t('workspace.execLog') }}</strong>
          <span v-if="statusLabel" class="drawer-status">{{ statusLabel }}</span>
          <span v-if="latestLogLine" class="drawer-snippet">{{ latestLogLine }}</span>
          <span v-else class="drawer-snippet muted">{{
            actionTools
              ? t("workspace.dependsOn", { tools: actionTools })
              : t("workspace.builtinTask")
          }}</span>
        </button>
        <div class="drawer-actions">
          <button
            v-if="nextTask"
            class="link"
            @click="continueWith(nextTask.id, result)"
          >
            {{ nextTask.label }} <Icon name="arrow" :size="14" />
          </button>
          <button v-if="result" class="link" @click="showOutput">
            <Icon name="folder" :size="14" />{{ t('workspace.openOutputDir') }}
          </button>
          <button
            type="button"
            class="drawer-toggle"
            :aria-expanded="drawerOpen"
            @click="drawerOpen = true"
          >
            {{ t('workspace.expandDrawer') }} <Icon name="chevronUp" :size="14" />
          </button>
        </div>
      </div>

      <div v-else ref="logSlot" class="drawer-body">
        <Teleport to="#full-logs" :disabled="!logExpanded">
          <section class="logs drawer-logs">
            <div class="row loghead">
              <h2><Icon name="terminal" :size="16" />{{ t('workspace.execLog') }}</h2>
              <span
                v-if="statusLabel"
                role="status"
                class="status"
                :class="{ failed: isFailedStatus }"
                >{{ statusLabel }}</span
              >
              <div class="logbuttons">
                <button
                  v-if="nextTask"
                  class="link"
                  @click="continueWith(nextTask.id, result)"
                >
                  {{ nextTask.label }} <Icon name="arrow" :size="14" />
                </button>
                <button v-if="result" class="link" @click="showOutput">
                  <Icon name="folder" :size="14" />{{ t('workspace.openOutputDir') }}
                </button>
                <button
                  class="link expand-log"
                  :title="logExpanded ? t('workspace.restoreLogTitle') : t('workspace.expandLogTitle')"
                  :aria-expanded="logExpanded"
                  @click="toggleLogs"
                >
                  <Icon
                    :name="logExpanded ? 'shrink' : 'expand'"
                    :size="14"
                  />{{ logExpanded ? t("workspace.restoreLog") : t("workspace.expandLog") }}
                </button>
                <button
                  :disabled="!displayed.length"
                  :title="copied ? t('common.copied') : t('workspace.copyLogLabel')"
                  :aria-label="t('workspace.copyLogLabel')"
                  @click="copyLogs"
                >
                  <Icon :name="copied ? 'check' : 'copy'" :size="15" />
                </button>
                <button
                  :disabled="!lines.length || running"
                  :title="t('workspace.clearLogTitle')"
                  :aria-label="t('workspace.clearLogTitle')"
                  @click="lines = []; clearLogView()"
                >
                  <Icon name="trash" :size="15" />
                </button>
                <button
                  v-if="!logExpanded"
                  :title="t('workspace.collapseDrawer')"
                  :aria-label="t('workspace.collapseDrawer')"
                  @click="drawerOpen = false"
                >
                  <Icon name="chevronDown" :size="15" />
                </button>
              </div>
            </div>
            <div ref="consoleEl" class="console" tabindex="0">
              <pre v-if="lines.length">{{ lines.join("\n") }}</pre>
              <p v-else class="empty-console">
                <Icon name="terminal" :size="15" />
                <span>{{ running ? t("workspace.preparingTools") : t("workspace.drawerEmpty") }}</span>
              </p>
            </div>
          </section>
        </Teleport>
      </div>
    </div>
  </main>

  <dialog ref="ruleDialog" aria-labelledby="rules-title">
    <h2 id="rules-title">{{ t('workspace.rulesTitle') }}</h2>
    <p>{{ t('workspace.rulesP1') }}</p>
    <div class="example">
      <code>pkg/A.smali</code><Icon name="arrow" :size="15" /><code
        >pkg/A.smali</code
      >
      <code>pkg/a.smali</code><Icon name="arrow" :size="15" /><code
        >pkg/a.1.smali</code
      >
    </div>
    <p>{{ t('workspace.rulesP2') }}</p>
    <p>{{ t('workspace.rulesP3') }}</p>
    <div class="buttons">
      <button class="primary" @click="ruleDialog.close()">{{ t('common.gotIt') }}</button>
    </div>
  </dialog>

  <dialog
    ref="closeDialog"
    class="close-confirm-dialog"
    aria-labelledby="close-confirm-title"
  >
    <div class="close-confirm-head">
      <span class="close-confirm-badge" aria-hidden="true">
        <Icon name="info" :size="18" />
      </span>
      <div class="close-confirm-copy">
        <h2 id="close-confirm-title">{{ t("closeConfirm.title") }}</h2>
        <p>{{ t("closeConfirm.subtitle") }}</p>
      </div>
      <button
        type="button"
        class="close-confirm-x"
        :aria-label="t('common.close')"
        @click="closeDialog.close()"
      >
        <Icon name="close" :size="15" />
      </button>
    </div>

    <ul v-if="closePrompt.tasks.length" class="close-task-list">
      <li v-for="taskKey in closePrompt.tasks" :key="taskKey">
        <span class="close-task-dot" aria-hidden="true"></span>
        <span>{{ t("closeConfirm.tasks." + taskKey) }}</span>
      </li>
    </ul>

    <p class="close-confirm-note">{{ t("closeConfirm.note") }}</p>

    <div class="buttons">
      <button
        ref="closeKeepBtn"
        type="button"
        class="secondary"
        @click="closeDialog.close()"
      >
        {{ t("closeConfirm.keepRunning") }}
      </button>
      <button
        type="button"
        class="danger-btn"
        @click="confirmForceClose"
      >
        {{ t("closeConfirm.quitAnyway") }}
      </button>
    </div>
  </dialog>
</template>
