<script setup>
import { computed, onMounted, ref } from "vue";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { basename } from "./actions";
import { copyText } from "./clipboard";
import Icon from "./Icon.vue";
import { useT } from "./i18n";

const { t } = useT();

const projectPath = ref("");
const loading = ref(false);
const error = ref("");
const report = ref(null);
const copiedTip = ref("");
let copyTimer;

const errorCount = computed(
  () => (report.value?.findings || []).filter((f) => f.status === "error").length,
);
const warnCount = computed(
  () => (report.value?.findings || []).filter((f) => f.status === "warn").length,
);

async function scan(path = projectPath.value) {
  if (loading.value) return;
  if (!isTauri()) {
    error.value = t("workspace.desktopOnlyFileError");
    return;
  }
  loading.value = true;
  error.value = "";
  try {
    report.value = await invoke("inspect_android_project", {
      path: path || null,
    });
  } catch (e) {
    error.value = String(e);
  } finally {
    loading.value = false;
  }
}

async function chooseProject() {
  if (loading.value) return;
  if (!isTauri()) {
    error.value = t("workspace.desktopOnlyFileError");
    return;
  }
  try {
    const selected = await open({
      directory: true,
      multiple: false,
      title: t("projectDoctor.pickTitle"),
    });
    if (!selected || Array.isArray(selected)) return;
    projectPath.value = selected;
    await scan(selected);
  } catch (e) {
    error.value = String(e);
  }
}

function clearProject() {
  projectPath.value = "";
  void scan("");
}

async function copySuggestion(text) {
  clearTimeout(copyTimer);
  try {
    await copyText(text);
    copiedTip.value = text;
    copyTimer = setTimeout(() => {
      copiedTip.value = "";
    }, 1500);
  } catch {
    /* ignore */
  }
}

onMounted(() => {
  void scan("");
});
</script>

<template>
  <section class="panel doctor-picker">
    <div class="row doctor-picker-head">
      <div>
        <h2>{{ t("projectDoctor.projectHeading") }}</h2>
        <p>{{ t("projectDoctor.projectDesc") }}</p>
      </div>
      <div class="doctor-actions">
        <button
          type="button"
          class="primary"
          :disabled="loading"
          @click="chooseProject"
        >
          <Icon name="folder" :size="15" />{{
            projectPath ? t("projectDoctor.switchProject") : t("projectDoctor.chooseProject")
          }}
        </button>
        <button
          v-if="projectPath"
          type="button"
          class="secondary"
          :disabled="loading"
          @click="clearProject"
        >
          {{ t("projectDoctor.clearProject") }}
        </button>
        <button
          type="button"
          class="secondary"
          :disabled="loading"
          @click="scan()"
        >
          <Icon name="refresh" :class="{ spin: loading }" :size="15" />{{
            t("environment.recheck")
          }}
        </button>
      </div>
    </div>

    <div v-if="projectPath" class="selected-project">
      <Icon name="folder" :size="15" />
      <strong class="mono">{{ basename(projectPath) }}</strong>
      <span class="path">{{ projectPath }}</span>
    </div>
  </section>

  <p v-if="error" class="notice error" role="alert">{{ error }}</p>
  <p v-else-if="loading && !report" class="notice" role="status">
    {{ t("projectDoctor.scanning") }}
  </p>

  <template v-if="report">
    <section v-if="report.project" class="panel doctor-card">
      <div class="row card-head">
        <h2>{{ t("projectDoctor.configHeading") }}</h2>
        <span class="hint">
          {{
            report.project.modulesScanned.length
              ? t("projectDoctor.modulesScanned", {
                  modules: report.project.modulesScanned.slice(0, 6).join(", "),
                })
              : t("projectDoctor.rootOnly")
          }}
        </span>
      </div>
      <div class="config-grid">
        <div class="cfg-item">
          <small>Gradle</small>
          <strong class="mono">{{ report.project.gradleVersion || "-" }}</strong>
        </div>
        <div class="cfg-item">
          <small>AGP</small>
          <strong class="mono">{{ report.project.agpVersion || "-" }}</strong>
        </div>
        <div class="cfg-item">
          <small>Kotlin</small>
          <strong class="mono">{{ report.project.kotlinVersion || "-" }}</strong>
        </div>
        <div class="cfg-item">
          <small>compileSdk / targetSdk / minSdk</small>
          <strong class="mono">
            {{ report.project.compileSdk ?? "-" }} /
            {{ report.project.targetSdk ?? "-" }} /
            {{ report.project.minSdk ?? "-" }}
          </strong>
        </div>
        <div class="cfg-item">
          <small>NDK</small>
          <strong class="mono">{{ report.project.ndkVersion || "-" }}</strong>
        </div>
      </div>
    </section>

    <section class="panel doctor-card">
      <div class="row card-head">
        <h2>{{ t("projectDoctor.findingsHeading") }}</h2>
        <div class="finding-pills">
          <span v-if="errorCount" class="stat-pill error">
            {{ t("projectDoctor.errorCount", { count: errorCount }) }}
          </span>
          <span v-if="warnCount" class="stat-pill warn">
            {{ t("projectDoctor.warnCount", { count: warnCount }) }}
          </span>
          <span v-if="!errorCount && !warnCount" class="stat-pill ok">
            {{ t("projectDoctor.allClear") }}
          </span>
        </div>
      </div>

      <div class="finding-list">
        <div
          v-for="(item, idx) in report.findings"
          :key="idx"
          class="finding-row"
          :class="item.status"
        >
          <div class="finding-top">
            <span class="status-badge" :class="item.status">
              {{ t("projectDoctor.status." + item.status) }}
            </span>
            <strong>{{ item.title }}</strong>
          </div>
          <p class="finding-detail">{{ item.detail }}</p>
          <div v-if="item.suggestion" class="finding-fix">
            <code>{{ item.suggestion }}</code>
            <button
              type="button"
              class="link compact"
              @click="copySuggestion(item.suggestion)"
            >
              <Icon
                :name="copiedTip === item.suggestion ? 'check' : 'copy'"
                :size="13"
              />{{
                copiedTip === item.suggestion ? t("common.copied") : t("common.copy")
              }}
            </button>
          </div>
        </div>
      </div>
    </section>

    <section class="panel doctor-card">
      <div class="row card-head">
        <h2>{{ t("projectDoctor.machineHeading") }}</h2>
        <span class="hint">{{ t("projectDoctor.readOnlyNote") }}</span>
      </div>

      <div class="machine-block">
        <h3>{{ t("projectDoctor.jdksLabel") }} ({{ report.machine.jdks.length }})</h3>
        <div v-if="report.machine.jdks.length" class="inventory-list">
          <div
            v-for="jdk in report.machine.jdks"
            :key="jdk.path"
            class="inventory-row"
          >
            <span class="inv-tag">
              JDK {{ jdk.major }}
              <em v-if="jdk.isJavaHome" class="active-badge">JAVA_HOME</em>
            </span>
            <span class="mono">{{ jdk.version }} · {{ jdk.source }}</span>
            <span class="path">{{ jdk.path }}</span>
          </div>
        </div>
        <p v-else class="hint">{{ t("projectDoctor.noneDetected") }}</p>
      </div>

      <div class="machine-block">
        <h3>Android Studio ({{ report.machine.studios.length }})</h3>
        <div v-if="report.machine.studios.length" class="inventory-list">
          <div
            v-for="studio in report.machine.studios"
            :key="studio.path"
            class="inventory-row"
          >
            <span class="inv-tag">{{ studio.name }}</span>
            <span class="mono">{{ studio.version || "-" }}</span>
            <span class="path">{{ studio.path }}</span>
          </div>
        </div>
        <p v-else class="hint">{{ t("projectDoctor.noneDetected") }}</p>
      </div>

      <div class="machine-block">
        <h3>Android SDK ({{ report.machine.sdks.length }})</h3>
        <div v-if="report.machine.sdks.length" class="sdk-list">
          <div
            v-for="sdk in report.machine.sdks"
            :key="sdk.root"
            class="sdk-item"
          >
            <div class="sdk-head">
              <strong>{{ sdk.source }}</strong>
              <span class="path">{{ sdk.root }}</span>
            </div>
            <div class="sdk-meta">
              <span>
                <b>Platforms:</b>
                {{ sdk.platforms.length ? sdk.platforms.map((p) => "API " + p).join(", ") : "-" }}
              </span>
              <span>
                <b>Build-Tools:</b>
                {{ sdk.buildTools.length ? sdk.buildTools.slice(0, 6).join(", ") : "-" }}
              </span>
              <span>
                <b>NDK:</b>
                {{ sdk.ndks.length ? sdk.ndks.slice(0, 6).join(", ") : "-" }}
              </span>
            </div>
          </div>
        </div>
        <p v-else class="hint">{{ t("projectDoctor.noneDetected") }}</p>
      </div>
    </section>
  </template>
</template>

<style scoped>
.doctor-picker,
.doctor-card {
  padding: 18px 20px;
  display: flex;
  flex-direction: column;
  gap: 14px;
}
.doctor-picker-head,
.card-head {
  align-items: flex-start;
  gap: 14px;
}
.doctor-picker-head > :first-child,
.card-head > :first-child {
  min-width: 0;
  flex: 1;
}
.doctor-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: none;
  flex-wrap: nowrap;
}
.selected-project {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 9px 12px;
  border-radius: 9px;
  background: var(--surface-2);
  border: 1px solid var(--line-soft);
  font-size: 12.5px;
  min-width: 0;
}
.selected-project .path {
  color: var(--muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.config-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
  gap: 10px;
}
.cfg-item {
  padding: 10px 12px;
  border-radius: 9px;
  background: var(--surface-2);
  border: 1px solid var(--line-soft);
  display: flex;
  flex-direction: column;
  gap: 3px;
}
.cfg-item small {
  font-size: 11px;
  color: var(--muted);
}
.cfg-item strong {
  font-size: 13.5px;
  color: var(--ink-strong);
}
.finding-pills {
  display: flex;
  gap: 6px;
}
.stat-pill {
  padding: 2px 9px;
  border-radius: 999px;
  font-size: 11.5px;
  font-weight: 500;
}
.stat-pill.ok {
  background: var(--success-bg);
  color: var(--success);
}
.stat-pill.warn {
  background: var(--soft);
  color: var(--warn-ink);
}
.stat-pill.error {
  background: var(--error-bg);
  color: var(--error-ink);
}
.finding-list {
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.finding-row {
  padding: 12px 14px;
  border-radius: 10px;
  border: 1px solid var(--line-soft);
  background: var(--surface-2);
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.finding-row.error {
  border-color: var(--error-border);
  background: var(--error-bg);
}
.finding-top {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 13.5px;
}
.status-badge {
  padding: 1px 7px;
  border-radius: 5px;
  font-size: 11px;
  font-weight: 600;
  flex: none;
}
.status-badge.ok {
  background: var(--success-bg);
  color: var(--success);
}
.status-badge.warn {
  background: var(--soft);
  color: var(--warn-ink);
}
.status-badge.error {
  background: var(--surface);
  color: var(--error-ink);
}
.status-badge.info {
  background: var(--soft);
  color: var(--muted);
}
.finding-detail {
  margin: 0;
  font-size: 12.5px;
  line-height: 1.6;
  color: var(--ink-secondary);
}
.finding-fix {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 7px 10px;
  border-radius: 8px;
  background: var(--surface);
  border: 1px solid var(--line-soft);
}
.finding-fix code {
  font-family: var(--font-mono);
  font-size: 11.5px;
  color: var(--code-ink);
  overflow-wrap: anywhere;
}
.compact {
  padding: 2px 4px;
  font-size: 12px;
  flex: none;
}
.machine-block {
  border-top: 1px solid var(--line-soft);
  padding-top: 12px;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.machine-block h3 {
  margin: 0;
  font-size: 13px;
  font-weight: 600;
  color: var(--ink-secondary);
}
.inventory-list,
.sdk-list {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.inventory-row {
  display: grid;
  grid-template-columns: 150px 180px minmax(0, 1fr);
  gap: 10px;
  align-items: center;
  padding: 7px 10px;
  border-radius: 8px;
  background: var(--surface-2);
  font-size: 12px;
}
.inv-tag {
  font-weight: 600;
  color: var(--ink-strong);
  display: inline-flex;
  align-items: center;
  gap: 6px;
}
.active-badge {
  font-style: normal;
  font-size: 10px;
  padding: 1px 5px;
  border-radius: 4px;
  background: var(--success-bg);
  color: var(--success);
  font-family: var(--font-mono);
}
.sdk-item {
  padding: 10px 12px;
  border-radius: 9px;
  background: var(--surface-2);
  border: 1px solid var(--line-soft);
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.sdk-head {
  display: flex;
  align-items: baseline;
  gap: 10px;
  flex-wrap: wrap;
  font-size: 12.5px;
}
.sdk-meta {
  display: flex;
  flex-direction: column;
  gap: 3px;
  font-family: var(--font-mono);
  font-size: 11.5px;
  color: var(--muted);
}
.sdk-meta b {
  color: var(--ink-secondary);
  margin-right: 4px;
}
.mono {
  font-family: var(--font-mono);
  font-variant-numeric: tabular-nums;
}
.path {
  font-family: var(--font-mono);
  font-size: 11.5px;
  color: var(--muted);
  overflow-wrap: anywhere;
}
@media (max-width: 820px) {
  .inventory-row {
    grid-template-columns: 1fr;
    gap: 3px;
  }
}
</style>
