<script setup>
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { version as appVersion } from "../src-tauri/tauri.conf.json";
import { formatBytes } from "./apkBrowse";
import { copyText } from "./clipboard";
import { formatDiagnostics, formatPlatform } from "./diagnostics";
import { useEnvironment } from "./environment";
import { useT } from "./i18n";
import { blocks as mdBlocks, inline as mdInline } from "./markdown";
import Icon from "./Icon.vue";

const RELEASES_URL = "https://github.com/vampire-locker/apkdev-toolkit/releases";

const props = defineProps({
  theme: { type: String, default: "system" },
  resolvedTheme: { type: String, default: "light" },
  localePref: { type: String, default: "system" },
  resolvedLocale: { type: String, default: "zh-CN" },
});
const emit = defineEmits(["open-proxy"]);

const { t } = useT();
const env = useEnvironment();
const runtime = ref({ version: appVersion, os: "", arch: "" });
const copied = ref(false);
const copyError = ref("");
const checkingUpdate = ref(false);
const updateInfo = ref(null);
const updateError = ref("");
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

const noteBlocks = computed(() =>
  updateInfo.value?.notes ? mdBlocks(updateInfo.value.notes) : [],
);

const publishedDate = computed(() => {
  const raw = updateInfo.value?.publishedAt;
  if (!raw) return "";
  const d = new Date(raw);
  if (Number.isNaN(d.getTime())) return raw.slice(0, 10);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
});

async function checkUpdates() {
  if (checkingUpdate.value) return;
  if (!isTauri()) {
    updateError.value = t("about.desktopOnlyUpdate");
    return;
  }
  checkingUpdate.value = true;
  updateError.value = "";
  try {
    updateInfo.value = await invoke("check_for_updates");
  } catch (e) {
    updateInfo.value = null;
    updateError.value = String(e);
  } finally {
    checkingUpdate.value = false;
  }
}

async function openRelease(url) {
  if (!url) return;
  if (!isTauri()) {
    window.open(url, "_blank", "noopener,noreferrer");
    return;
  }
  try {
    await invoke("open_release_url", { url });
  } catch (e) {
    updateError.value = String(e);
  }
}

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
    <div class="identity-row">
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
      <div class="identity-actions">
        <button
          type="button"
          class="secondary"
          :disabled="checkingUpdate"
          @click="checkUpdates"
        >
          <Icon
            name="refresh"
            :class="{ spin: checkingUpdate }"
            :size="15"
          />{{
            checkingUpdate
              ? t("about.checkingUpdates")
              : t("about.checkUpdates")
          }}
        </button>
      </div>
    </div>

    <div v-if="updateError" class="update-box error" role="alert">
      <p>{{ updateError }}</p>
      <div class="update-actions">
        <button
          type="button"
          class="secondary compact-btn"
          @click="emit('open-proxy')"
        >
          {{ t("about.openProxySettings") }}
        </button>
        <button
          type="button"
          class="link"
          @click="openRelease(RELEASES_URL)"
        >
          {{ t("about.openReleasesPage") }}
          <Icon name="external" :size="13" />
        </button>
      </div>
    </div>

    <div
      v-else-if="updateInfo && !updateInfo.hasUpdate"
      class="update-box latest"
      role="status"
    >
      <div class="update-latest-row">
        <span class="latest-copy">
          <Icon name="check" :size="15" />
          {{
            t("about.upToDate", {
              version: updateInfo.currentVersion,
            })
          }}
        </span>
        <button
          type="button"
          class="link"
          @click="openRelease(updateInfo.releaseUrl)"
        >
          {{ t("about.viewReleaseNotes") }}
          <Icon name="external" :size="13" />
        </button>
      </div>
    </div>

    <div
      v-else-if="updateInfo && updateInfo.hasUpdate"
      class="update-box available"
      role="status"
    >
      <div class="update-head">
        <div>
          <strong>
            {{
              t("about.newVersionTitle", {
                latest: updateInfo.latestVersion,
              })
            }}
          </strong>
          <span class="update-sub">
            v{{ updateInfo.currentVersion }} → v{{ updateInfo.latestVersion }}
            <template v-if="publishedDate"> · {{ publishedDate }}</template>
          </span>
        </div>
        <span class="new-badge">{{ t("about.newBadge") }}</span>
      </div>

      <div v-if="noteBlocks.length" class="release-notes">
        <template v-for="(block, bi) in noteBlocks" :key="bi">
          <pre v-if="block.tag === 'pre'"><code>{{ block.text }}</code></pre>
          <hr v-else-if="block.tag === 'hr'" />
          <table v-else-if="block.tag === 'table'" class="release-table">
            <thead>
              <tr>
                <th v-for="(cell, ci) in block.rows[0]" :key="ci">{{ cell }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="(row, ri) in block.rows.slice(1)" :key="ri">
                <td v-for="(cell, ci) in row" :key="ci">{{ cell }}</td>
              </tr>
            </tbody>
          </table>
          <ul v-else-if="block.tag === 'ul'">
            <li v-for="(item, ii) in block.items" :key="ii">
              <component
                :is="tok.tag"
                v-for="(tok, ti) in mdInline(item)"
                :key="ti"
                >{{ tok.text }}</component
              >
            </li>
          </ul>
          <ol v-else-if="block.tag === 'ol'">
            <li v-for="(item, ii) in block.items" :key="ii">
              <component
                :is="tok.tag"
                v-for="(tok, ti) in mdInline(item)"
                :key="ti"
                >{{ tok.text }}</component
              >
            </li>
          </ol>
          <component :is="block.tag" v-else>
            <component
              :is="tok.tag"
              v-for="(tok, ti) in mdInline(block.text)"
              :key="ti"
              >{{ tok.text }}</component
            >
          </component>
        </template>
      </div>

      <div class="update-actions">
        <button
          v-if="updateInfo.recommendedAsset"
          type="button"
          class="primary compact-btn"
          @click="openRelease(updateInfo.recommendedAsset.downloadUrl)"
        >
          <Icon name="down" :size="14" />{{
            updateInfo.recommendedAsset.size > 0
              ? t("about.downloadAsset", {
                  name: updateInfo.recommendedAsset.name,
                  size: formatBytes(updateInfo.recommendedAsset.size),
                })
              : t("about.downloadAssetNoSize", {
                  name: updateInfo.recommendedAsset.name,
                })
          }}
        </button>
        <button
          type="button"
          class="secondary compact-btn"
          @click="openRelease(updateInfo.releaseUrl)"
        >
          <Icon name="external" :size="14" />{{ t("about.openReleasesPage") }}
        </button>
        <button
          v-if="updateInfo.checksumsUrl"
          type="button"
          class="link"
          @click="openRelease(updateInfo.checksumsUrl)"
        >
          SHA256SUMS
          <Icon name="external" :size="13" />
        </button>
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
.identity-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 14px;
  flex-wrap: wrap;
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
.identity-actions {
  display: flex;
  align-items: center;
  gap: 8px;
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
.update-box {
  padding: 13px 15px;
  border-radius: 10px;
  border: 1px solid var(--line);
  background: var(--surface-soft);
  display: flex;
  flex-direction: column;
  gap: 10px;
  font-size: 13px;
}
.update-box.error {
  border-color: var(--error-border);
  background: var(--error-bg);
  color: var(--error-ink);
}
.update-box.error p {
  margin: 0;
  color: var(--error-ink);
}
.update-box.error .link {
  color: var(--error-ink);
}
.update-box.latest {
  border-color: color-mix(in srgb, var(--success) 26%, transparent);
  background: var(--success-bg);
}
.update-latest-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
}
.latest-copy {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: var(--success);
  font-weight: 500;
}
.update-box.available {
  border-color: var(--primary-border);
  background: var(--surface-soft);
}
.update-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
}
.update-head strong {
  display: block;
  font-size: 14px;
  color: var(--ink-strong);
}
.update-sub {
  display: block;
  margin-top: 2px;
  font-family: var(--font-mono);
  font-size: 12px;
  color: var(--muted);
}
.new-badge {
  padding: 2px 8px;
  border-radius: 999px;
  background: var(--primary-bg);
  color: var(--primary-ink);
  font-size: 11px;
  font-weight: 600;
  flex: none;
}
.release-notes {
  max-height: 220px;
  overflow: auto;
  padding: 10px 12px;
  border-radius: 8px;
  border: 1px solid var(--line-soft);
  background: var(--surface);
  font-size: 12.5px;
  line-height: 1.6;
  color: var(--ink);
  user-select: text;
}
.release-notes :is(h3, h4, h5, h6) {
  margin: 8px 0 4px;
  font-size: 13px;
  font-weight: 600;
  color: var(--ink-strong);
}
.release-notes :is(h3, h4, h5, h6):first-child {
  margin-top: 0;
}
.release-notes :is(ul, ol) {
  margin: 4px 0 8px;
  padding-left: 18px;
}
.release-notes p {
  margin: 4px 0;
  color: var(--ink);
}
.release-notes code {
  font-family: var(--font-mono);
  font-size: 11.5px;
  padding: 1px 4px;
  border-radius: 4px;
  background: var(--soft);
}
.release-notes pre {
  position: static;
  margin: 6px 0;
  padding: 8px 10px;
  border-radius: 6px;
  background: var(--surface-2);
  overflow: auto;
}
.update-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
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
