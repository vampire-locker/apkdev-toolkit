<script setup>
import { computed, ref, watch } from "vue";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { basename } from "./actions";
import { formatBytes, formatSignedBytes } from "./apkBrowse";
import { buildDiffMarkdown, filterDiffEntries } from "./apkDiff";
import DropArt from "./DropArt.vue";
import Icon from "./Icon.vue";
import { useT } from "./i18n";

const props = defineProps({
  dragging: { type: Boolean, default: false },
});
const emit = defineEmits(["busy"]);
const { t, locale } = useT();

const basePath = ref("");
const targetPath = ref("");
const loading = ref(false);
const error = ref("");
const notice = ref("");
const exportedPath = ref("");
const result = ref(null);

const statusFilter = ref("all");
const categoryFilter = ref("all");
const query = ref("");
const pageLimit = ref(200);

watch([statusFilter, categoryFilter, query], () => {
  pageLimit.value = 200;
});

const filteredEntries = computed(() =>
  result.value
    ? filterDiffEntries(result.value.entries, {
        status: statusFilter.value,
        category: categoryFilter.value,
        query: query.value,
      })
    : [],
);
const visibleEntries = computed(() =>
  filteredEntries.value.slice(0, pageLimit.value),
);

const activeCategories = computed(() =>
  (result.value?.categories || []).filter(
    (c) => c.baseCount > 0 || c.targetCount > 0,
  ),
);

const metaRows = computed(() => {
  if (!result.value?.metadata) return [];
  const { aaptAvailable, base, target } = result.value.metadata;
  const rows = [];
  if (aaptAvailable) {
    rows.push(
      { label: t("diff.fieldPackage"), base: base.packageName, target: target.packageName },
      { label: t("diff.fieldVersionName"), base: base.versionName, target: target.versionName },
      { label: t("diff.fieldVersionCode"), base: base.versionCode, target: target.versionCode },
      { label: t("diff.fieldMinSdk"), base: base.minSdk, target: target.minSdk },
      { label: t("diff.fieldTargetSdk"), base: base.targetSdk, target: target.targetSdk },
    );
  }
  const baseAbis = (base.abis || []).join(", ");
  const targetAbis = (target.abis || []).join(", ");
  if (baseAbis || targetAbis) {
    rows.push({ label: t("diff.fieldAbis"), base: baseAbis, target: targetAbis });
  }
  return rows
    .filter((r) => r.base || r.target)
    .map((r) => ({ ...r, changed: r.base !== r.target }));
});

function acceptDrop(paths) {
  if (loading.value || !Array.isArray(paths) || !paths.length) return;
  error.value = "";
  const apks = paths.filter((p) => /\.apk$/i.test(p));
  if (!apks.length) {
    error.value = t("diff.onlyApkDrop");
    return;
  }
  if (apks.length >= 2) {
    basePath.value = apks[0];
    targetPath.value = apks[1];
    result.value = null;
    void runCompare();
    return;
  }
  if (!basePath.value) {
    basePath.value = apks[0];
  } else if (!targetPath.value) {
    targetPath.value = apks[0];
  } else {
    targetPath.value = apks[0];
  }
  result.value = null;
}

defineExpose({ acceptDrop });

async function choose(side) {
  if (loading.value) return;
  if (!isTauri()) {
    error.value = t("workspace.desktopOnlyFileError");
    return;
  }
  try {
    const selected = await open({
      filters: [{ name: "APK", extensions: ["apk"] }],
    });
    if (!selected) return;
    error.value = "";
    if (side === "base") basePath.value = selected;
    else targetPath.value = selected;
    result.value = null;
  } catch (e) {
    error.value = String(e);
  }
}

function swap() {
  if (loading.value) return;
  const prev = basePath.value;
  basePath.value = targetPath.value;
  targetPath.value = prev;
  result.value = null;
}

async function runCompare() {
  if (loading.value) return;
  if (!basePath.value || !targetPath.value) {
    error.value = t("diff.selectBothError");
    return;
  }
  if (!isTauri()) {
    error.value = t("workspace.desktopOnlyFileError");
    return;
  }
  loading.value = true;
  error.value = "";
  notice.value = "";
  exportedPath.value = "";
  emit("busy", true);
  try {
    result.value = await invoke("diff_apks", {
      basePath: basePath.value,
      targetPath: targetPath.value,
    });
    statusFilter.value = "all";
    categoryFilter.value = "all";
    query.value = "";
    pageLimit.value = 200;
  } catch (e) {
    error.value = String(e);
  } finally {
    loading.value = false;
    emit("busy", false);
  }
}

async function exportReport() {
  if (!result.value || loading.value) return;
  if (!isTauri()) {
    error.value = t("workspace.desktopOnlyFileError");
    return;
  }
  error.value = "";
  notice.value = "";
  exportedPath.value = "";
  const stem = `${basename(result.value.basePath).replace(/\.apk$/i, "")}_vs_${basename(result.value.targetPath).replace(/\.apk$/i, "")}.md`;
  try {
    const dest = await save({
      defaultPath: stem,
      filters: [{ name: "Markdown", extensions: ["md"] }],
    });
    if (!dest) return;
    const markdown = buildDiffMarkdown(result.value, locale.value);
    const saved = await invoke("export_diff_report", {
      path: dest,
      content: markdown,
    });
    exportedPath.value = saved;
    notice.value = t("diff.exportedNotice", { path: basename(saved) });
  } catch (e) {
    error.value = String(e);
  }
}

async function showExported() {
  if (!exportedPath.value) return;
  try {
    await invoke("show_location", { path: exportedPath.value });
  } catch (e) {
    error.value = String(e);
  }
}

function deltaClass(delta) {
  if (delta > 0) return "pos";
  if (delta < 0) return "neg";
  return "";
}

function elfStatusLabel(side) {
  if (!side) return "";
  if (side.status === "misaligned") {
    return t("diff.elfBad", { count: side.summary.misaligned64 });
  }
  if (side.status === "error") return t("verification.status.error");
  if (side.summary.libs64 === 0) return t("diff.elfNone");
  return t("diff.elfOk", { count: side.summary.libs64 });
}
</script>

<template>
  <header>
    <div>
      <h1>{{ t("actions.diff.label") }}</h1>
      <p>{{ t("actions.diff.desc") }}</p>
    </div>
    <button
      v-if="result"
      type="button"
      class="secondary"
      :disabled="loading"
      @click="exportReport"
    >
      <Icon name="down" :size="15" />{{ t("diff.exportMarkdown") }}
    </button>
  </header>

  <section
    class="panel picker-card"
    :class="{ dragging }"
  >
    <div class="slots">
      <button
        type="button"
        class="slot"
        :class="{ filled: !!basePath }"
        :disabled="loading"
        @click="choose('base')"
      >
        <span class="slot-tag">{{ t("diff.baseLabel") }}</span>
        <div class="slot-body">
          <DropArt compact />
          <span class="selected">
            <strong>{{
              basePath ? basename(basePath) : t("diff.pickBase")
            }}</strong>
            <span :class="basePath ? 'path' : 'slot-hint'">{{
              basePath || t("diff.pickHint")
            }}</span>
          </span>
        </div>
      </button>

      <button
        type="button"
        class="swap-btn"
        :disabled="loading || (!basePath && !targetPath)"
        :title="t('diff.swapTitle')"
        :aria-label="t('diff.swapTitle')"
        @click="swap"
      >
        <Icon name="swap" :size="16" />
      </button>

      <button
        type="button"
        class="slot"
        :class="{ filled: !!targetPath }"
        :disabled="loading"
        @click="choose('target')"
      >
        <span class="slot-tag">{{ t("diff.targetLabel") }}</span>
        <div class="slot-body">
          <DropArt compact />
          <span class="selected">
            <strong>{{
              targetPath ? basename(targetPath) : t("diff.pickTarget")
            }}</strong>
            <span :class="targetPath ? 'path' : 'slot-hint'">{{
              targetPath || t("diff.pickHint")
            }}</span>
          </span>
        </div>
      </button>
    </div>

    <div class="row picker-foot">
      <span class="hint">
        <Icon name="verify" :size="14" />{{ t("diff.toolsHint") }}
      </span>
      <button
        type="button"
        class="primary"
        :disabled="loading || !basePath || !targetPath"
        @click="runCompare"
      >
        <Icon v-if="loading" name="refresh" class="spin" :size="15" />{{
          loading ? t("diff.comparing") : t("actions.diff.submit")
        }}
        <Icon v-if="!loading" name="arrow" :size="15" />
      </button>
    </div>
  </section>

  <p v-if="error" class="notice error" role="alert">{{ error }}</p>
  <div v-if="notice" class="notice" role="status">
    <span>{{ notice }}</span>
    <button
      v-if="exportedPath"
      type="button"
      class="link"
      @click="showExported"
    >
      {{ t("jsonProfiles.openContainingDir") }} <Icon name="arrow" :size="14" />
    </button>
  </div>

  <template v-if="result">
    <section class="kpi-grid">
      <div class="panel kpi">
        <span class="kpi-label">{{ t("diff.kpiSize") }}</span>
        <strong class="kpi-val" :class="deltaClass(result.fileSizeDelta)">{{
          formatSignedBytes(result.fileSizeDelta)
        }}</strong>
        <span class="kpi-sub"
          >{{ formatBytes(result.baseFileSize) }} →
          {{ formatBytes(result.targetFileSize) }}</span
        >
      </div>

      <div class="panel kpi">
        <span class="kpi-label">{{ t("diff.kpiFiles") }}</span>
        <strong class="kpi-val mono-counts">
          <span class="add">+{{ result.addedCount }}</span>
          <span class="rem">-{{ result.removedCount }}</span>
          <span class="mod">~{{ result.modifiedCount }}</span>
        </strong>
        <span class="kpi-sub">{{
          t("diff.unchangedSub", { count: result.unchangedCount })
        }}</span>
      </div>

      <div class="panel kpi">
        <span class="kpi-label">{{ t("diff.kpiCert") }}</span>
        <strong
          class="kpi-val"
          :class="{
            warn: result.signature.certChanged,
            ok:
              result.signature.apksignerAvailable &&
              !result.signature.certChanged,
          }"
        >
          {{
            !result.signature.apksignerAvailable
              ? t("diff.certSkipped")
              : result.signature.certChanged
                ? t("diff.certChanged")
                : t("diff.certSame")
          }}
        </strong>
        <span class="kpi-sub">
          {{
            result.signature.apksignerAvailable
              ? `${result.signature.base.status} → ${result.signature.target.status}`
              : t("diff.needApksigner")
          }}
        </span>
      </div>

      <div class="panel kpi">
        <span class="kpi-label">{{ t("diff.kpiElf") }}</span>
        <strong
          class="kpi-val"
          :class="{
            warn: result.targetElf.status === 'misaligned',
            ok: result.targetElf.status === 'passed',
          }"
        >
          {{ elfStatusLabel(result.targetElf) }}
        </strong>
        <span class="kpi-sub"
          >{{ t("diff.baseShort") }}: {{ elfStatusLabel(result.baseElf) }}</span
        >
      </div>
    </section>

    <section v-if="metaRows.length || result.metadata.permissionsAdded.length || result.metadata.permissionsRemoved.length" class="panel section-card">
      <div class="row section-head">
        <h2>{{ t("diff.metaHeading") }}</h2>
        <span v-if="!result.metadata.aaptAvailable" class="hint">{{
          t("diff.aaptUnavailableHint")
        }}</span>
      </div>

      <div v-if="metaRows.length" class="meta-table">
        <div class="meta-row meta-head">
          <span>{{ t("diff.colField") }}</span>
          <span>{{ t("diff.baseShort") }}</span>
          <span>{{ t("diff.targetShort") }}</span>
        </div>
        <div
          v-for="row in metaRows"
          :key="row.label"
          class="meta-row"
          :class="{ changed: row.changed }"
        >
          <span class="muted">{{ row.label }}</span>
          <span class="mono">{{ row.base || "-" }}</span>
          <span class="mono">{{ row.target || "-" }}</span>
        </div>
      </div>

      <div v-if="result.metadata.aaptAvailable" class="perm-box">
        <div
          v-if="
            !result.metadata.permissionsAdded.length &&
            !result.metadata.permissionsRemoved.length
          "
          class="hint"
        >
          {{ t("diff.noPermChanges") }}
        </div>
        <div v-else class="perm-list">
          <span
            v-for="perm in result.metadata.permissionsAdded"
            :key="'+' + perm"
            class="perm-chip add"
            >+ {{ perm }}</span
          >
          <span
            v-for="perm in result.metadata.permissionsRemoved"
            :key="'-' + perm"
            class="perm-chip rem"
            >- {{ perm }}</span
          >
        </div>
      </div>
    </section>

    <section v-if="result.signature.apksignerAvailable" class="panel section-card">
      <div class="row section-head">
        <h2>{{ t("diff.sigHeading") }}</h2>
        <span
          class="sig-pill"
          :class="result.signature.certChanged ? 'warn' : 'ok'"
        >
          {{
            result.signature.certChanged
              ? t("diff.certChanged")
              : t("diff.certSame")
          }}
        </span>
      </div>
      <p v-if="result.signature.certChanged" class="notice error sig-warn">
        {{ t("diff.certChangedWarning") }}
      </p>
      <div class="sig-grid">
        <div class="sig-col">
          <span class="muted">{{ t("diff.baseLabel") }}</span>
          <div class="mono">
            {{ result.signature.base.status }}
            <template v-if="result.signature.base.schemes.length">
              ({{ result.signature.base.schemes.join(", ") }})
            </template>
          </div>
          <code
            v-for="fp in result.signature.base.certSha256"
            :key="fp"
            class="fp"
            >{{ fp }}</code
          >
        </div>
        <div class="sig-col">
          <span class="muted">{{ t("diff.targetLabel") }}</span>
          <div class="mono">
            {{ result.signature.target.status }}
            <template v-if="result.signature.target.schemes.length">
              ({{ result.signature.target.schemes.join(", ") }})
            </template>
          </div>
          <code
            v-for="fp in result.signature.target.certSha256"
            :key="fp"
            class="fp"
            >{{ fp }}</code
          >
        </div>
      </div>
    </section>

    <section class="panel section-card">
      <div class="row section-head">
        <h2>{{ t("diff.categoryHeading") }}</h2>
        <span class="hint">{{ t("diff.compressedNote") }}</span>
      </div>
      <div class="cat-table">
        <div class="cat-row cat-head">
          <span>{{ t("diff.colCategory") }}</span>
          <span class="num">{{ t("diff.baseShort") }}</span>
          <span class="num">{{ t("diff.targetShort") }}</span>
          <span class="num">{{ t("diff.colDelta") }}</span>
        </div>
        <div v-for="cat in activeCategories" :key="cat.id" class="cat-row">
          <span>{{ t("browser.cat." + cat.id) }}</span>
          <span class="num">{{ formatBytes(cat.baseCompressed) }}</span>
          <span class="num">{{ formatBytes(cat.targetCompressed) }}</span>
          <span class="num" :class="deltaClass(cat.compressedDelta)">{{
            formatSignedBytes(cat.compressedDelta)
          }}</span>
        </div>
      </div>
    </section>

    <section class="panel section-card">
      <div class="row section-head">
        <h2>{{ t("diff.filesHeading") }}</h2>
        <span class="hint">{{
          t("diff.filesMatched", { count: filteredEntries.length })
        }}</span>
      </div>
      <div class="toolbar">
        <div class="pills">
          <button
            type="button"
            class="pill"
            :class="{ active: statusFilter === 'all' }"
            @click="statusFilter = 'all'"
          >
            {{ t("diff.filterAll") }} ({{ result.entries.length }})
          </button>
          <button
            type="button"
            class="pill"
            :class="{ active: statusFilter === 'added' }"
            @click="statusFilter = 'added'"
          >
            {{ t("diff.statusAdded") }} ({{ result.addedCount }})
          </button>
          <button
            type="button"
            class="pill"
            :class="{ active: statusFilter === 'removed' }"
            @click="statusFilter = 'removed'"
          >
            {{ t("diff.statusRemoved") }} ({{ result.removedCount }})
          </button>
          <button
            type="button"
            class="pill"
            :class="{ active: statusFilter === 'modified' }"
            @click="statusFilter = 'modified'"
          >
            {{ t("diff.statusModified") }} ({{ result.modifiedCount }})
          </button>
        </div>
        <select
          v-model="categoryFilter"
          class="compact-select"
          :aria-label="t('diff.colCategory')"
        >
          <option value="all">{{ t("browser.cat.all") }}</option>
          <option
            v-for="cat in activeCategories"
            :key="cat.id"
            :value="cat.id"
          >
            {{ t("browser.cat." + cat.id) }}
          </option>
        </select>
        <input
          v-model="query"
          type="search"
          class="search-input"
          :placeholder="t('browser.searchPlaceholder')"
          :aria-label="t('browser.searchPlaceholder')"
        />
      </div>

      <div class="diff-head">
        <span>{{ t("diff.colStatus") }}</span>
        <span>{{ t("browser.colName") }}</span>
        <span class="num">{{ t("diff.baseShort") }}</span>
        <span class="num">{{ t("diff.targetShort") }}</span>
        <span class="num">{{ t("diff.colDelta") }}</span>
      </div>
      <div class="diff-list">
        <div
          v-for="item in visibleEntries"
          :key="item.path"
          class="diff-row"
        >
          <span>
            <span class="badge" :class="item.status">{{
              item.status === "added"
                ? t("diff.statusAdded")
                : item.status === "removed"
                  ? t("diff.statusRemoved")
                  : t("diff.statusModified")
            }}</span>
          </span>
          <span class="mono-path" :title="item.path">{{ item.path }}</span>
          <span class="num">{{ formatBytes(item.baseCompressed) }}</span>
          <span class="num">{{ formatBytes(item.targetCompressed) }}</span>
          <span class="num" :class="deltaClass(item.compressedDelta)">{{
            formatSignedBytes(item.compressedDelta)
          }}</span>
        </div>

        <div v-if="filteredEntries.length > pageLimit" class="load-more">
          <button
            type="button"
            class="secondary compact-btn"
            @click="pageLimit += 300"
          >
            {{
              t("browser.showMore", {
                shown: pageLimit,
                total: filteredEntries.length,
              })
            }}
          </button>
        </div>

        <p v-if="!filteredEntries.length" class="empty-list">
          {{
            result.entries.length
              ? t("browser.noMatches")
              : t("diff.noFileChanges")
          }}
        </p>
      </div>
    </section>
  </template>
</template>

<style scoped>
.picker-card {
  padding: 18px 20px;
  display: flex;
  flex-direction: column;
  gap: 16px;
}
.picker-card.dragging {
  border-color: var(--accent);
  background: var(--drop-hover-bg);
}
.slots {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 36px minmax(0, 1fr);
  align-items: center;
  gap: 10px;
}
.slot {
  width: 100%;
  padding: 13px 15px;
  border-radius: 12px;
  border: 1px dashed var(--drop-border);
  background: var(--drop-bg);
  flex-direction: column;
  align-items: stretch;
  gap: 10px;
  text-align: left;
  white-space: normal;
}
.slot.filled {
  border-style: solid;
  border-color: var(--line);
  background: var(--surface-soft);
}
.slot:not(:disabled):hover {
  border-color: var(--btn-hover-border);
  background: var(--drop-hover-bg);
}
.slot-tag {
  font-size: 11px;
  font-weight: 600;
  color: var(--muted);
  letter-spacing: 0.02em;
}
.slot-body {
  display: flex;
  align-items: center;
  gap: 12px;
  min-width: 0;
}
.slot-hint {
  font-size: 12px;
  color: var(--muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.swap-btn {
  width: 34px;
  height: 34px;
  border-radius: 9px;
  border: 1px solid var(--btn-border);
  background: var(--btn-bg);
  color: var(--ink-secondary);
}
.swap-btn:not(:disabled):hover {
  background: var(--btn-hover-bg);
  border-color: var(--btn-hover-border);
  color: var(--ink-strong);
}
.picker-foot {
  padding-top: 4px;
  border-top: 1px solid var(--line-soft);
}

.kpi-grid {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 12px;
}
.kpi {
  padding: 14px 16px;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.kpi-label {
  font-size: 11.5px;
  color: var(--muted);
}
.kpi-val {
  font-family: var(--font-mono);
  font-size: 16px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  color: var(--ink-strong);
}
.kpi-val.pos {
  color: var(--warn-ink);
}
.kpi-val.neg,
.kpi-val.ok {
  color: var(--success);
}
.kpi-val.warn {
  color: var(--error-ink);
}
.kpi-sub {
  font-size: 11.5px;
  color: var(--muted-2);
  font-family: var(--font-mono);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.mono-counts {
  display: flex;
  gap: 8px;
  font-size: 14.5px;
}
.mono-counts .add {
  color: var(--success);
}
.mono-counts .rem {
  color: var(--error-ink);
}
.mono-counts .mod {
  color: var(--warn-ink);
}

.section-card {
  overflow: hidden;
}
.section-head {
  min-height: 44px;
  padding: 0 18px;
  border-bottom: 1px solid var(--line-soft);
}
.meta-table,
.cat-table {
  display: flex;
  flex-direction: column;
}
.meta-row {
  display: grid;
  grid-template-columns: 120px minmax(0, 1fr) minmax(0, 1fr);
  gap: 12px;
  padding: 9px 18px;
  font-size: 12.5px;
  border-bottom: 1px solid var(--line-soft);
}
.meta-row:last-child {
  border-bottom: 0;
}
.meta-head,
.cat-head,
.diff-head {
  font-size: 11.5px;
  font-weight: 500;
  color: var(--muted);
  background: var(--surface-soft);
}
.meta-row.changed {
  background: var(--surface-subtle);
}
.meta-row.changed span:last-child {
  font-weight: 600;
  color: var(--ink-strong);
}
.mono {
  font-family: var(--font-mono);
  font-size: 12px;
  overflow-wrap: anywhere;
}
.muted {
  color: var(--muted);
}

.perm-box {
  padding: 12px 18px;
  border-top: 1px solid var(--line-soft);
}
.perm-list {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.perm-chip {
  font-family: var(--font-mono);
  font-size: 11.5px;
  padding: 3px 8px;
  border-radius: 6px;
}
.perm-chip.add {
  background: var(--success-bg);
  color: var(--success);
}
.perm-chip.rem {
  background: var(--error-bg);
  color: var(--error-ink);
}

.sig-pill {
  font-size: 11.5px;
  font-weight: 500;
  padding: 2px 9px;
  border-radius: 999px;
}
.sig-pill.ok {
  background: var(--success-bg);
  color: var(--success);
}
.sig-pill.warn {
  background: var(--error-bg);
  color: var(--error-ink);
}
.sig-warn {
  margin: 12px 18px 0;
}
.sig-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 16px;
  padding: 14px 18px;
}
.sig-col {
  display: flex;
  flex-direction: column;
  gap: 5px;
  font-size: 12.5px;
}
.fp {
  font-size: 11px;
  color: var(--muted);
  overflow-wrap: anywhere;
}

.cat-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 110px 110px 110px;
  gap: 12px;
  padding: 9px 18px;
  font-size: 12.5px;
  border-bottom: 1px solid var(--line-soft);
}
.cat-row:last-child {
  border-bottom: 0;
}

.toolbar {
  padding: 12px 16px;
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  border-bottom: 1px solid var(--line-soft);
}
.pills {
  display: flex;
  gap: 6px;
  flex-wrap: wrap;
}
.pill {
  height: 28px;
  padding: 0 10px;
  border-radius: 999px;
  font-size: 12px;
  color: var(--ink-secondary);
  background: var(--surface-soft);
  border: 1px solid var(--line);
}
.pill.active {
  background: var(--primary-bg);
  border-color: var(--primary-border);
  color: var(--primary-ink);
}
.compact-select {
  width: auto !important;
  height: 30px !important;
  line-height: 28px !important;
  font-size: 12px !important;
}
.search-input {
  flex: 1 1 180px;
  height: 30px !important;
  font-size: 12.5px !important;
}

.diff-head,
.diff-row {
  display: grid;
  grid-template-columns: 74px minmax(0, 1fr) 92px 92px 98px;
  align-items: center;
  gap: 10px;
  padding: 0 16px;
}
.diff-head {
  height: 34px;
  border-bottom: 1px solid var(--line-soft);
}
.diff-list {
  max-height: 420px;
  overflow: auto;
}
.diff-row {
  min-height: 36px;
  font-size: 12.5px;
  border-bottom: 1px solid var(--line-soft);
}
.diff-row:last-child {
  border-bottom: 0;
}
.diff-row:hover {
  background: var(--surface-soft);
}
.mono-path {
  font-family: var(--font-mono);
  font-size: 12px;
  color: var(--ink);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.badge {
  display: inline-block;
  padding: 1px 7px;
  border-radius: 5px;
  font-size: 11px;
  font-weight: 500;
}
.badge.added {
  background: var(--success-bg);
  color: var(--success);
}
.badge.removed {
  background: var(--error-bg);
  color: var(--error-ink);
}
.badge.modified {
  background: var(--soft);
  color: var(--warn-ink);
}
.num {
  text-align: right;
  font-family: var(--font-mono);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
  color: var(--ink-secondary);
  white-space: nowrap;
}
.num.pos {
  color: var(--warn-ink);
}
.num.neg {
  color: var(--success);
}
.load-more {
  padding: 12px;
  display: flex;
  justify-content: center;
}
.empty-list {
  padding: 28px 16px;
  text-align: center;
  color: var(--muted-2);
  font-size: 13px;
}

@media (max-width: 960px) {
  .kpi-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .slots {
    grid-template-columns: 1fr;
  }
  .swap-btn {
    justify-self: center;
  }
}
</style>
