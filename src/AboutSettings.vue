<script setup>
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { version as appVersion } from "../src-tauri/tauri.conf.json";
import { copyText } from "./clipboard";
import { formatDiagnostics, formatPlatform } from "./diagnostics";
import { useEnvironment } from "./environment";
import { useT } from "./i18n";
import Icon from "./Icon.vue";

const props = defineProps({
  theme: { type: String, default: "system" },
  resolvedTheme: { type: String, default: "light" },
  localePref: { type: String, default: "system" },
  resolvedLocale: { type: String, default: "zh-CN" },
});

const { t } = useT();
const env = useEnvironment();
const runtime = ref({ version: appVersion, os: "", arch: "" });
const copied = ref(false);
const copyError = ref("");
let timer;

onMounted(async () => {
  if (!isTauri()) {
    const ua = navigator.userAgent || "";
    runtime.value = {
      version: appVersion,
      os: /Mac/i.test(ua) ? "macos" : /Win/i.test(ua) ? "windows" : "linux",
      arch: "",
    };
    return;
  }
  try {
    runtime.value = await invoke("app_diagnostics");
  } catch {
    /* Fall back to bundled version metadata */
  }
});

const platformText = computed(() =>
  formatPlatform(runtime.value.os, runtime.value.arch),
);

const diagnosticText = computed(() =>
  formatDiagnostics({
    version: runtime.value.version || appVersion,
    os: runtime.value.os,
    arch: runtime.value.arch,
    theme: props.theme,
    resolvedTheme: props.resolvedTheme,
    locale: props.localePref,
    resolvedLocale: props.resolvedLocale,
    envStatus: env.status.value,
    checks: env.checks.value,
  }),
);

async function copyDiagnostics() {
  clearTimeout(timer);
  copyError.value = "";
  try {
    await copyText(diagnosticText.value);
    copied.value = true;
    timer = setTimeout(() => {
      copied.value = false;
    }, 1800);
  } catch {
    copyError.value = t("resultPanel.copyFailed");
  }
}

onBeforeUnmount(() => clearTimeout(timer));
</script>

<template>
  <section class="panel about-card">
    <div class="identity">
      <img src="./mark.svg" alt="" width="44" height="44" />
      <div>
        <div class="title-row">
          <h2>APKDev</h2>
          <span class="ver-pill">v{{ runtime.version || appVersion }}</span>
        </div>
        <p>{{ t("about.tagline") }}</p>
      </div>
    </div>

    <div class="meta-list">
      <div class="meta-row">
        <span class="k">{{ t("about.versionLabel") }}</span>
        <span class="v mono">v{{ runtime.version || appVersion }}</span>
      </div>
      <div class="meta-row">
        <span class="k">{{ t("about.platformLabel") }}</span>
        <span class="v mono">{{ platformText }}</span>
      </div>
      <div class="meta-row">
        <span class="k">{{ t("about.stackLabel") }}</span>
        <span class="v mono">Tauri 2 · Vue 3 · Rust</span>
      </div>
      <div class="meta-row">
        <span class="k">{{ t("about.privacyLabel") }}</span>
        <span class="v">{{ t("about.privacyValue") }}</span>
      </div>
      <div class="meta-row">
        <span class="k">{{ t("about.noticesLabel") }}</span>
        <span class="v">{{ t("about.noticesValue") }}</span>
      </div>
    </div>
  </section>

  <section class="panel diag-card">
    <div class="row diag-head">
      <div>
        <h2>{{ t("about.diagnosticsHeading") }}</h2>
        <p>{{ t("about.diagnosticsDesc") }}</p>
      </div>
      <button type="button" class="secondary" @click="copyDiagnostics">
        <Icon :name="copied ? 'check' : 'copy'" :size="15" />{{
          copied ? t("about.copiedDiagnostics") : t("about.copyDiagnostics")
        }}
      </button>
    </div>
    <p v-if="copyError" class="notice error" role="alert">{{ copyError }}</p>
    <pre class="diag-pre" tabindex="0">{{ diagnosticText }}</pre>
  </section>
</template>

<style scoped>
.about-card,
.diag-card {
  padding: 20px 22px;
  display: flex;
  flex-direction: column;
  gap: 18px;
}
.identity {
  display: flex;
  align-items: center;
  gap: 14px;
}
.identity img {
  border-radius: 11px;
  box-shadow: 0 3px 10px #0000001c;
  flex: none;
}
.title-row {
  display: flex;
  align-items: center;
  gap: 8px;
}
.title-row h2 {
  font-size: 17px;
  letter-spacing: -0.02em;
}
.ver-pill {
  padding: 2px 8px;
  border-radius: 999px;
  background: var(--soft);
  color: var(--ink-secondary);
  font-family: var(--font-mono);
  font-size: 11.5px;
  font-weight: 500;
  font-variant-numeric: tabular-nums;
}
.meta-list {
  display: flex;
  flex-direction: column;
  border-top: 1px solid var(--line-soft);
}
.meta-row {
  display: grid;
  grid-template-columns: 128px minmax(0, 1fr);
  gap: 12px;
  padding: 10px 0;
  border-bottom: 1px solid var(--line-soft);
  font-size: 13px;
}
.meta-row:last-child {
  border-bottom: 0;
  padding-bottom: 0;
}
.k {
  color: var(--muted);
}
.v {
  color: var(--ink);
}
.mono {
  font-family: var(--font-mono);
  font-size: 12.5px;
  font-variant-numeric: tabular-nums;
}
.diag-head {
  align-items: flex-start;
}
.diag-card h2 {
  font-size: 15.5px;
}
.diag-pre {
  position: static;
  margin: 0;
  padding: 13px 15px;
  border-radius: 10px;
  background: var(--surface-2);
  border: 1px solid var(--line-soft);
  font-family: var(--font-mono);
  font-size: 12px;
  line-height: 1.7;
  color: var(--code-ink);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  user-select: text;
}
</style>
