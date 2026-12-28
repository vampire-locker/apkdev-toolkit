<script setup>
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { basename } from "./actions";
import {
  buildDirectoryView,
  compressionRatio,
  decodedXmlFileName,
  filterEntries,
  findTextMatches,
  formatBytes,
  formatJsonPreview,
  isPreviewablePath,
  sortEntries,
  splitHighlightedSegments,
} from "./apkBrowse";
import { copyText } from "./clipboard";
import DropArt from "./DropArt.vue";
import Icon from "./Icon.vue";
import { useT } from "./i18n";

const props = defineProps({
  apk: { type: String, default: "" },
  dragging: { type: Boolean, default: false },
});
const emit = defineEmits(["apk-selected", "busy"]);
const { t } = useT();

const listing = ref(null);
const loading = ref(false);
const error = ref("");
const notice = ref("");
const extractedPath = ref("");
const query = ref("");
const category = ref("all");
const compression = ref("all");
const viewMode = ref("tree");
const sortBy = ref("compressed");
const currentDir = ref("");
const pageLimit = ref(200);
const extracting = ref("");
const exportingDecoded = ref(false);
const previewDialog = ref();
const previewSearchInput = ref();
const previewCodeEl = ref();
const previewLoading = ref(false);
const previewData = ref(null);
const previewEntry = ref(null);
const previewError = ref("");
const previewNotice = ref("");
const previewSavedPath = ref("");
const previewQuery = ref("");
const activeHit = ref(0);
const prettyJson = ref(true);
const copiedPreview = ref(false);
let copyTimer;

const formattedJson = computed(() =>
  previewData.value?.kind === "text" && previewData.value.text
    ? formatJsonPreview(previewData.value.text)
    : null,
);

const previewDisplayText = computed(() => {
  if (!["text", "axml"].includes(previewData.value?.kind)) return "";
  if (prettyJson.value && formattedJson.value) return formattedJson.value;
  return previewData.value.text || "";
});

const isTextPreview = computed(() =>
  ["text", "axml"].includes(previewData.value?.kind),
);

const previewSearch = computed(() =>
  isTextPreview.value
    ? findTextMatches(previewDisplayText.value, previewQuery.value)
    : { matches: [], capped: false },
);

const previewSegments = computed(() => {
  if (!isTextPreview.value) return [];
  const matches = previewSearch.value.matches;
  const idx = matches.length ? activeHit.value : -1;
  return splitHighlightedSegments(previewDisplayText.value, matches, idx);
});

watch([previewDisplayText, previewQuery], () => {
  activeHit.value = 0;
  if (previewSearch.value.matches.length) {
    scrollActiveHit();
  }
});

function scrollActiveHit() {
  nextTick(() => {
    const el = previewCodeEl.value?.querySelector("mark.hit.active");
    el?.scrollIntoView({ block: "center", behavior: "smooth" });
  });
}

function jumpHit(delta) {
  const total = previewSearch.value.matches.length;
  if (!total) return;
  activeHit.value = (activeHit.value + delta + total) % total;
  scrollActiveHit();
}

function onPreviewKeydown(e) {
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "f" && isTextPreview.value) {
    e.preventDefault();
    previewSearchInput.value?.focus();
    previewSearchInput.value?.select();
  }
}

onBeforeUnmount(() => clearTimeout(copyTimer));

const isHeroEmpty = computed(() => !listing.value && !loading.value);
const effectiveFlat = computed(
  () => viewMode.value === "flat" || !!query.value.trim(),
);

const filtered = computed(() =>
  listing.value
    ? filterEntries(listing.value.entries, {
        query: query.value,
        category: category.value,
        compression: compression.value,
      })
    : [],
);

const flatSorted = computed(() => sortEntries(filtered.value, sortBy.value));
const visibleFlat = computed(() => flatSorted.value.slice(0, pageLimit.value));

const treeView = computed(() =>
  buildDirectoryView(filtered.value, currentDir.value, sortBy.value),
);
const visibleTreeFiles = computed(() =>
  treeView.value.files.slice(0, pageLimit.value),
);

const categoryColors = {
  dex: "var(--cat-dex)",
  lib: "var(--cat-lib)",
  res: "var(--cat-res)",
  assets: "var(--cat-assets)",
  meta: "var(--cat-meta)",
  other: "var(--cat-other)",
};

const activeCategories = computed(() =>
  (listing.value?.categories || []).filter((c) => c.count > 0),
);

const totalCompressedForBar = computed(() =>
  Math.max(1, listing.value?.totalCompressed || 0),
);

watch([query, category, compression, viewMode, currentDir, sortBy], () => {
  pageLimit.value = 200;
});

watch(
  () => props.apk,
  (path) => {
    if (path && path !== listing.value?.path) {
      void loadApk(path);
    }
  },
  { immediate: true },
);

async function chooseApk() {
  if (!isTauri()) {
    error.value = t("workspace.desktopOnlyFileError");
    return;
  }
  try {
    const selected = await open({
      filters: [{ name: "APK", extensions: ["apk"] }],
    });
    if (selected) {
      emit("apk-selected", selected);
      await loadApk(selected);
    }
  } catch (e) {
    error.value = String(e);
  }
}

async function loadApk(path) {
  if (!path) return;
  if (!isTauri()) {
    error.value = t("workspace.desktopOnlyFileError");
    return;
  }
  loading.value = true;
  error.value = "";
  notice.value = "";
  extractedPath.value = "";
  emit("busy", true);
  try {
    const data = await invoke("browse_apk", { path });
    listing.value = data;
    currentDir.value = "";
    query.value = "";
    category.value = "all";
    compression.value = "all";
    pageLimit.value = 200;
  } catch (e) {
    error.value = String(e);
  } finally {
    loading.value = false;
    emit("busy", false);
  }
}

async function extract(entry, fromPreview = false) {
  if (!listing.value || extracting.value) return;
  if (!isTauri()) {
    error.value = t("workspace.desktopOnlyFileError");
    return;
  }
  error.value = "";
  notice.value = "";
  extractedPath.value = "";
  if (fromPreview) {
    previewError.value = "";
    previewNotice.value = "";
    previewSavedPath.value = "";
  }
  const defaultName = basename(entry.path);
  try {
    const dest = await save({ defaultPath: defaultName });
    if (!dest) return;
    extracting.value = entry.path;
    const written = await invoke("extract_apk_entry", {
      apkPath: listing.value.path,
      entryPath: entry.path,
      destPath: dest,
    });
    const message = t("browser.extractedNotice", {
      name: defaultName,
      size: formatBytes(written),
    });
    extractedPath.value = dest;
    notice.value = message;
    if (fromPreview) {
      previewSavedPath.value = dest;
      previewNotice.value = message;
    }
  } catch (e) {
    if (fromPreview) previewError.value = String(e);
    else error.value = String(e);
  } finally {
    extracting.value = "";
  }
}

async function exportDecodedXml() {
  if (!listing.value || !previewEntry.value || exportingDecoded.value) return;
  if (!isTauri()) {
    previewError.value = t("workspace.desktopOnlyFileError");
    return;
  }
  previewError.value = "";
  previewNotice.value = "";
  previewSavedPath.value = "";
  const defaultName = decodedXmlFileName(previewEntry.value.path);
  try {
    const dest = await save({
      defaultPath: defaultName,
      filters: [{ name: "XML", extensions: ["xml"] }],
    });
    if (!dest) return;
    exportingDecoded.value = true;
    const written = await invoke("export_decoded_entry", {
      apkPath: listing.value.path,
      entryPath: previewEntry.value.path,
      destPath: dest,
    });
    const message = t("browser.exportedDecodedNotice", {
      name: basename(dest),
      size: formatBytes(written),
    });
    previewSavedPath.value = dest;
    previewNotice.value = message;
    extractedPath.value = dest;
    notice.value = message;
  } catch (e) {
    previewError.value = String(e);
  } finally {
    exportingDecoded.value = false;
  }
}

async function showLocation(path) {
  if (!path) return;
  try {
    await invoke("show_location", { path });
  } catch (e) {
    error.value = String(e);
  }
}

async function showExtracted() {
  await showLocation(extractedPath.value);
}

function resetFilters() {
  query.value = "";
  category.value = "all";
  compression.value = "all";
  currentDir.value = "";
}

async function openPreview(entry) {
  if (!listing.value || previewLoading.value) return;
  if (!isTauri()) {
    error.value = t("workspace.desktopOnlyFileError");
    return;
  }
  previewEntry.value = entry;
  previewData.value = null;
  previewError.value = "";
  previewNotice.value = "";
  previewSavedPath.value = "";
  previewQuery.value = "";
  activeHit.value = 0;
  prettyJson.value = true;
  copiedPreview.value = false;
  previewLoading.value = true;
  previewDialog.value?.showModal();
  previewDialog.value?.focus({ preventScroll: true });
  try {
    previewData.value = await invoke("preview_apk_entry", {
      apkPath: listing.value.path,
      entryPath: entry.path,
    });
  } catch (e) {
    previewError.value = String(e);
  } finally {
    previewLoading.value = false;
  }
}

function resetPreviewState() {
  previewData.value = null;
  previewEntry.value = null;
  previewError.value = "";
  previewNotice.value = "";
  previewSavedPath.value = "";
  previewQuery.value = "";
  activeHit.value = 0;
}

async function copyPreviewText() {
  if (!previewDisplayText.value) return;
  clearTimeout(copyTimer);
  try {
    await copyText(previewDisplayText.value);
    copiedPreview.value = true;
    copyTimer = setTimeout(() => {
      copiedPreview.value = false;
    }, 1500);
  } catch {
    previewError.value = t("resultPanel.copyFailed");
  }
}
</script>

<template>
  <template v-if="isHeroEmpty">
    <header>
      <div>
        <h1>{{ t("actions.browse.label") }}</h1>
        <p>{{ t("actions.browse.desc") }}</p>
      </div>
    </header>
    <div class="hero-stage">
      <button
        type="button"
        class="hero-drop"
        :class="{ dragging }"
        :disabled="loading"
        @click="chooseApk"
      >
        <DropArt />
        <span class="hero-copy">
          <strong>{{ t("workspace.dropApk") }}</strong>
          <span>{{ t("browser.heroHint") }}</span>
        </span>
        <span class="primary hero-cta">
          <Icon name="folder" :size="15" />{{ t("workspace.chooseFile") }}
        </span>
      </button>
      <p class="hero-meta">
        <Icon name="verify" :size="14" />
        <span>{{ t("browser.heroMeta") }}</span>
      </p>
    </div>
    <p v-if="error" class="notice error" role="alert">{{ error }}</p>
  </template>

  <template v-else>
    <header>
      <div>
        <h1>{{ t("actions.browse.label") }}</h1>
        <p>{{ t("actions.browse.desc") }}</p>
      </div>
      <button
        type="button"
        class="secondary"
        :disabled="loading"
        @click="chooseApk"
      >
        <Icon name="folder" :size="15" />{{ t("logcat.reselect") }}
      </button>
    </header>

    <p v-if="loading" class="notice" role="status">
      {{ t("browser.loading") }}
    </p>
    <p v-if="error" class="notice error" role="alert">{{ error }}</p>
    <div v-if="notice" class="notice" role="status">
      <span>{{ notice }}</span>
      <button
        v-if="extractedPath"
        type="button"
        class="link"
        @click="showExtracted"
      >
        {{ t("jsonProfiles.openContainingDir") }}
        <Icon name="arrow" :size="14" />
      </button>
    </div>

    <template v-if="listing">
      <section class="panel summary-card">
        <div class="file-bar" :class="{ dragging }">
          <button
            type="button"
            class="file-trigger"
            :disabled="loading"
            @click="chooseApk"
          >
            <DropArt compact />
            <span class="selected">
              <strong>{{ basename(listing.path) }}</strong>
              <span class="path">{{ listing.path }}</span>
            </span>
          </button>
          <div class="stat-chips">
            <span class="stat-chip">
              <small>{{ t("browser.archiveSize") }}</small>
              <b>{{ formatBytes(listing.fileSize) }}</b>
            </span>
            <span class="stat-chip">
              <small>{{ t("browser.uncompressed") }}</small>
              <b>{{ formatBytes(listing.totalSize) }}</b>
            </span>
            <span class="stat-chip">
              <small>{{ t("browser.fileCount") }}</small>
              <b>{{ listing.totalCount }}</b>
            </span>
          </div>
        </div>

        <div class="breakdown">
          <div class="bar-track" aria-hidden="true">
            <span
              v-for="cat in activeCategories"
              :key="cat.id"
              class="bar-seg"
              :style="{
                width: Math.max(1.5, (cat.compressedSize / totalCompressedForBar) * 100) + '%',
                background: categoryColors[cat.id],
              }"
              :title="`${t('browser.cat.' + cat.id)}: ${formatBytes(cat.compressedSize)}`"
            ></span>
          </div>
          <div class="legend">
            <button
              type="button"
              class="pill"
              :class="{ active: category === 'all' }"
              @click="category = 'all'"
            >
              {{ t("browser.cat.all") }}
              <span>{{ listing.totalCount }}</span>
            </button>
            <button
              v-for="cat in activeCategories"
              :key="cat.id"
              type="button"
              class="pill"
              :class="{ active: category === cat.id }"
              @click="category = category === cat.id ? 'all' : cat.id"
            >
              <i class="swatch" :style="{ background: categoryColors[cat.id] }"></i>
              {{ t("browser.cat." + cat.id) }}
              <span>{{ formatBytes(cat.compressedSize) }}</span>
            </button>
          </div>
        </div>
      </section>

      <section class="panel explorer-card">
        <div class="toolbar">
          <input
            v-model="query"
            type="search"
            class="search-input"
            :placeholder="t('browser.searchPlaceholder')"
            :aria-label="t('browser.searchPlaceholder')"
          />
          <select
            v-model="compression"
            class="compact-select"
            :aria-label="t('browser.compressionFilter')"
          >
            <option value="all">{{ t("browser.allCompression") }}</option>
            <option value="Stored">Stored ({{ listing.storedCount }})</option>
            <option value="Deflated">
              Deflated ({{ listing.deflatedCount }})
            </option>
          </select>
          <select
            v-model="sortBy"
            class="compact-select"
            :aria-label="t('browser.sortLabel')"
          >
            <option value="compressed">{{ t("browser.sortCompressed") }}</option>
            <option value="size">{{ t("browser.sortSize") }}</option>
            <option value="name">{{ t("browser.sortName") }}</option>
          </select>
          <div class="seg" role="group" :aria-label="t('browser.viewMode')">
            <button
              type="button"
              :aria-pressed="viewMode === 'tree'"
              @click="viewMode = 'tree'"
            >
              {{ t("browser.treeView") }}
            </button>
            <button
              type="button"
              :aria-pressed="viewMode === 'flat'"
              @click="viewMode = 'flat'"
            >
              {{ t("browser.flatView") }}
            </button>
          </div>
        </div>

        <div v-if="!effectiveFlat" class="breadcrumbs">
          <button
            type="button"
            class="crumb"
            :class="{ current: !currentDir }"
            @click="currentDir = ''"
          >
            {{ t("browser.rootDir") }}
          </button>
          <template v-for="(crumb, idx) in treeView.breadcrumbs" :key="crumb.path">
            <Icon name="chevronRight" :size="13" class="sep" />
            <button
              type="button"
              class="crumb"
              :class="{ current: idx === treeView.breadcrumbs.length - 1 }"
              @click="currentDir = crumb.path"
            >
              {{ crumb.name }}
            </button>
          </template>
          <span class="crumb-meta">
            {{ t("browser.matchedCount", { count: filtered.length }) }}
          </span>
        </div>
        <div v-else class="breadcrumbs">
          <span class="crumb current">
            {{ t("browser.matchedCount", { count: filtered.length }) }}
          </span>
          <button
            v-if="query || category !== 'all' || compression !== 'all'"
            type="button"
            class="link reset-link"
            @click="resetFilters"
          >
            {{ t("common.reset") }}
          </button>
        </div>

        <div class="table-head">
          <span>{{ t("browser.colName") }}</span>
          <span>{{ t("browser.colMethod") }}</span>
          <span class="num">{{ t("browser.colSize") }}</span>
          <span class="num">{{ t("browser.colCompressed") }}</span>
          <span class="num">{{ t("browser.colAction") }}</span>
        </div>

        <div class="entries">
          <template v-if="!effectiveFlat">
            <button
              v-if="currentDir"
              type="button"
              class="entry-row folder-row"
              @click="
                currentDir =
                  treeView.breadcrumbs.length > 1
                    ? treeView.breadcrumbs[treeView.breadcrumbs.length - 2].path
                    : ''
              "
            >
              <span class="entry-name">
                <Icon name="folder" :size="15" />
                <strong>..</strong>
              </span>
              <span class="method muted">{{ t("browser.parentDir") }}</span>
              <span class="num muted"></span>
              <span class="num muted"></span>
              <span class="num"></span>
            </button>

            <button
              v-for="dir in treeView.folders"
              :key="dir.path"
              type="button"
              class="entry-row folder-row"
              @click="currentDir = dir.path"
            >
              <span class="entry-name">
                <Icon name="folder" :size="15" />
                <strong>{{ dir.name }}/</strong>
                <small>{{ t("browser.folderItems", { count: dir.count }) }}</small>
              </span>
              <span class="method muted">{{ t("browser.folderLabel") }}</span>
              <span class="num">{{ formatBytes(dir.size) }}</span>
              <span class="num">{{ formatBytes(dir.compressedSize) }}</span>
              <span class="num muted">
                <Icon name="chevronRight" :size="14" />
              </span>
            </button>

            <div
              v-for="item in visibleTreeFiles"
              :key="item.path"
              class="entry-row"
            >
              <span class="entry-name" :title="item.path">
                <Icon name="file" :size="15" />
                <span class="mono-name">{{ item.name }}</span>
              </span>
              <span class="method">
                <span class="tag" :class="item.method.toLowerCase()">
                  {{ item.method }}
                </span>
              </span>
              <span class="num">{{ formatBytes(item.size) }}</span>
              <span class="num">
                {{ formatBytes(item.compressedSize) }}
                <small class="ratio">{{
                  compressionRatio(item.size, item.compressedSize)
                }}</small>
              </span>
              <span class="num row-actions">
                <button
                  v-if="isPreviewablePath(item.path)"
                  type="button"
                  class="extract-btn"
                  :disabled="previewLoading"
                  :title="t('browser.previewTitle')"
                  @click="openPreview(item)"
                >
                  <Icon name="eye" :size="14" />{{ t("browser.preview") }}
                </button>
                <button
                  type="button"
                  class="extract-btn"
                  :disabled="!!extracting"
                  :title="t('browser.extractTitle')"
                  @click="extract(item)"
                >
                  <Icon
                    :name="extracting === item.path ? 'refresh' : 'down'"
                    :class="{ spin: extracting === item.path }"
                    :size="14"
                  />{{ t("browser.extract") }}
                </button>
              </span>
            </div>

            <div
              v-if="treeView.files.length > pageLimit"
              class="load-more"
            >
              <button
                type="button"
                class="secondary compact-btn"
                @click="pageLimit += 300"
              >
                {{
                  t("browser.showMore", {
                    shown: pageLimit,
                    total: treeView.files.length,
                  })
                }}
              </button>
            </div>

            <p
              v-if="!treeView.folders.length && !treeView.files.length"
              class="empty-list"
            >
              {{ t("browser.noMatches") }}
            </p>
          </template>

          <template v-else>
            <div v-for="item in visibleFlat" :key="item.path" class="entry-row">
              <span class="entry-name" :title="item.path">
                <Icon name="file" :size="15" />
                <span class="mono-name">{{ item.path }}</span>
              </span>
              <span class="method">
                <span class="tag" :class="item.method.toLowerCase()">
                  {{ item.method }}
                </span>
              </span>
              <span class="num">{{ formatBytes(item.size) }}</span>
              <span class="num">
                {{ formatBytes(item.compressedSize) }}
                <small class="ratio">{{
                  compressionRatio(item.size, item.compressedSize)
                }}</small>
              </span>
              <span class="num row-actions">
                <button
                  v-if="isPreviewablePath(item.path)"
                  type="button"
                  class="extract-btn"
                  :disabled="previewLoading"
                  :title="t('browser.previewTitle')"
                  @click="openPreview(item)"
                >
                  <Icon name="eye" :size="14" />{{ t("browser.preview") }}
                </button>
                <button
                  type="button"
                  class="extract-btn"
                  :disabled="!!extracting"
                  :title="t('browser.extractTitle')"
                  @click="extract(item)"
                >
                  <Icon
                    :name="extracting === item.path ? 'refresh' : 'down'"
                    :class="{ spin: extracting === item.path }"
                    :size="14"
                  />{{ t("browser.extract") }}
                </button>
              </span>
            </div>

            <div v-if="flatSorted.length > pageLimit" class="load-more">
              <button
                type="button"
                class="secondary compact-btn"
                @click="pageLimit += 300"
              >
                {{
                  t("browser.showMore", {
                    shown: pageLimit,
                    total: flatSorted.length,
                  })
                }}
              </button>
            </div>

            <p v-if="!flatSorted.length" class="empty-list">
              {{ t("browser.noMatches") }}
            </p>
          </template>
        </div>
      </section>
    </template>
  </template>

  <dialog
    ref="previewDialog"
    class="preview-dialog"
    tabindex="-1"
    :aria-label="t('browser.previewDialogLabel')"
    @keydown="onPreviewKeydown"
    @close="resetPreviewState"
  >
    <div v-if="previewEntry" class="preview-shell">
      <div class="row preview-head">
        <div class="preview-title">
          <strong>{{ basename(previewEntry.path) }}</strong>
          <span class="path">{{ previewEntry.path }} · {{ formatBytes(previewEntry.size) }}</span>
        </div>
        <div class="preview-tools">
          <button
            v-if="formattedJson"
            type="button"
            class="secondary compact-btn"
            @click="prettyJson = !prettyJson"
          >
            {{ prettyJson ? t("browser.rawText") : t("browser.formatJson") }}
          </button>
          <button
            v-if="isTextPreview"
            type="button"
            class="secondary compact-btn"
            @click="copyPreviewText"
          >
            <Icon :name="copiedPreview ? 'check' : 'copy'" :size="14" />{{
              copiedPreview ? t("common.copied") : t("common.copy")
            }}
          </button>
          <button
            v-if="previewData?.kind === 'axml'"
            type="button"
            class="secondary compact-btn"
            :disabled="exportingDecoded"
            @click="exportDecodedXml"
          >
            <Icon
              :name="exportingDecoded ? 'refresh' : 'down'"
              :class="{ spin: exportingDecoded }"
              :size="14"
            />{{ t("browser.exportDecodedXml") }}
          </button>
          <button
            type="button"
            class="secondary compact-btn"
            :disabled="!!extracting"
            @click="extract(previewEntry, true)"
          >
            <Icon name="down" :size="14" />{{ t("browser.extract") }}
          </button>
          <button
            type="button"
            class="close-btn"
            :aria-label="t('common.close')"
            @click="previewDialog.close()"
          >
            <Icon name="close" :size="16" />
          </button>
        </div>
      </div>

      <div v-if="isTextPreview && !previewLoading && !previewError" class="preview-search">
        <Icon name="search" :size="14" class="search-ic" />
        <input
          ref="previewSearchInput"
          v-model="previewQuery"
          type="search"
          class="preview-search-input"
          :placeholder="t('browser.previewSearchPlaceholder')"
          :aria-label="t('browser.previewSearchPlaceholder')"
          @keydown.enter.prevent="jumpHit($event.shiftKey ? -1 : 1)"
        />
        <span v-if="previewQuery.trim()" class="match-count">
          <template v-if="previewSearch.matches.length">
            {{ activeHit + 1 }} / {{ previewSearch.matches.length
            }}{{ previewSearch.capped ? "+" : "" }}
          </template>
          <template v-else>
            {{ t("browser.previewSearchNoMatch") }}
          </template>
        </span>
        <div class="search-nav">
          <button
            type="button"
            class="nav-hit-btn"
            :disabled="!previewSearch.matches.length"
            :title="t('browser.previewSearchPrev')"
            :aria-label="t('browser.previewSearchPrev')"
            @click="jumpHit(-1)"
          >
            <Icon name="chevronUp" :size="14" />
          </button>
          <button
            type="button"
            class="nav-hit-btn"
            :disabled="!previewSearch.matches.length"
            :title="t('browser.previewSearchNext')"
            :aria-label="t('browser.previewSearchNext')"
            @click="jumpHit(1)"
          >
            <Icon name="chevronDown" :size="14" />
          </button>
        </div>
      </div>

      <div v-if="previewNotice" class="notice preview-notice" role="status">
        <span>{{ previewNotice }}</span>
        <button
          v-if="previewSavedPath"
          type="button"
          class="link"
          @click="showLocation(previewSavedPath)"
        >
          {{ t("jsonProfiles.openContainingDir") }}
          <Icon name="arrow" :size="14" />
        </button>
      </div>

      <p v-if="previewLoading" class="preview-state">
        <Icon name="refresh" class="spin" :size="15" />{{ t("browser.previewLoading") }}
      </p>
      <p v-else-if="previewError" class="notice error preview-notice" role="alert">
        {{ previewError }}
      </p>
      <template v-else-if="previewData">
        <p v-if="previewData.kind === 'axml'" class="notice preview-notice">
          {{
            previewData.truncated
              ? t("browser.previewAxmlTruncated")
              : t("browser.previewAxmlNotice")
          }}
        </p>
        <p v-else-if="previewData.kind === 'text' && previewData.truncated" class="notice preview-notice">
          {{ t("browser.previewTruncated") }}
        </p>
        <div
          v-if="isTextPreview"
          ref="previewCodeEl"
          class="preview-code"
          tabindex="0"
        >
          <pre><template v-for="(seg, idx) in previewSegments" :key="idx"><mark v-if="seg.matchIndex >= 0" class="hit" :class="{ active: seg.active }">{{ seg.text }}</mark><template v-else>{{ seg.text }}</template></template></pre>
        </div>
        <div v-else-if="previewData.kind === 'image'" class="preview-image-wrap">
          <img
            :src="`data:${previewData.mime};base64,${previewData.dataBase64}`"
            :alt="basename(previewData.path)"
          />
        </div>
        <p v-else-if="previewData.kind === 'binary_xml'" class="notice preview-notice">
          {{ t("browser.previewBinaryXml") }}
        </p>
        <p v-else-if="previewData.kind === 'image_too_large'" class="notice preview-notice">
          {{ t("browser.previewImageTooLarge") }}
        </p>
        <p v-else class="notice preview-notice">
          {{ t("browser.previewBinary") }}
        </p>
      </template>
    </div>
  </dialog>
</template>

<style scoped>
.summary-card {
  overflow: hidden;
  --cat-dex: #18181b;
  --cat-lib: #52525b;
  --cat-res: #8c8c96;
  --cat-assets: #b4b4be;
  --cat-meta: #109475;
  --cat-other: #d4d4dc;
}
:global(:root[data-theme="dark"]) .summary-card {
  --cat-dex: #f3f3f5;
  --cat-lib: #a1a1aa;
  --cat-res: #71717a;
  --cat-assets: #52525b;
  --cat-meta: #34d399;
  --cat-other: #3f3f46;
}

.stat-chips {
  display: flex;
  align-items: center;
  gap: 16px;
  flex: none;
}
.stat-chip {
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 1px;
}
.stat-chip small {
  font-size: 11px;
  color: var(--muted);
}
.stat-chip b {
  font-family: var(--font-mono);
  font-size: 13px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  color: var(--ink-strong);
}

.breakdown {
  padding: 12px 20px 14px;
  border-top: 1px solid var(--line-soft);
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.bar-track {
  height: 7px;
  border-radius: 999px;
  background: var(--soft);
  display: flex;
  overflow: hidden;
  gap: 2px;
}
.bar-seg {
  height: 100%;
  border-radius: 2px;
}
.legend {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.pill {
  height: 26px;
  padding: 0 9px;
  border-radius: 999px;
  font-size: 12px;
  color: var(--ink-secondary);
  background: var(--surface-soft);
  border: 1px solid var(--line);
  gap: 6px;
}
.pill:hover {
  border-color: var(--btn-hover-border);
  color: var(--ink-strong);
}
.pill.active {
  background: var(--primary-bg);
  border-color: var(--primary-border);
  color: var(--primary-ink);
}
.pill span {
  font-family: var(--font-mono);
  font-size: 11px;
  opacity: 0.78;
  font-variant-numeric: tabular-nums;
}
.swatch {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  flex: none;
}

.explorer-card {
  overflow: hidden;
}
.toolbar {
  padding: 12px 16px;
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  border-bottom: 1px solid var(--line-soft);
}
.search-input {
  flex: 1 1 200px;
  height: 32px !important;
  font-size: 12.5px !important;
}
.compact-select {
  width: auto !important;
  height: 32px !important;
  line-height: 30px !important;
  font-size: 12.5px !important;
  flex: none;
}
.seg {
  display: inline-flex;
  background: var(--seg-bg);
  padding: 3px;
  border-radius: 8px;
  border: 1px solid var(--line-soft);
  flex: none;
}
.seg button {
  height: 26px;
  padding: 0 10px;
  border-radius: 6px;
  font-size: 12px;
  color: var(--seg-ink);
}
.seg button[aria-pressed="true"] {
  background: var(--seg-active-bg);
  color: var(--seg-active-ink);
  font-weight: 600;
  box-shadow: var(--seg-active-shadow);
}

.breadcrumbs {
  padding: 8px 16px;
  display: flex;
  align-items: center;
  gap: 4px;
  flex-wrap: wrap;
  background: var(--surface-soft);
  border-bottom: 1px solid var(--line-soft);
  font-size: 12px;
}
.crumb {
  color: var(--link-ink);
  padding: 2px 5px;
  border-radius: 5px;
  font-size: 12px;
}
.crumb:hover {
  background: var(--soft);
  color: var(--ink-strong);
}
.crumb.current {
  color: var(--ink-strong);
  font-weight: 600;
}
.sep {
  color: var(--muted-2);
}
.crumb-meta,
.reset-link {
  margin-left: auto;
  font-size: 11.5px;
  color: var(--muted);
}

.table-head,
.entry-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 76px 84px 122px 168px;
  align-items: center;
  gap: 10px;
  padding: 0 16px;
}
.table-head {
  height: 34px;
  font-size: 11.5px;
  font-weight: 500;
  color: var(--muted);
  border-bottom: 1px solid var(--line-soft);
  background: var(--surface);
}
.entries {
  max-height: 460px;
  overflow: auto;
}
.entry-row {
  min-height: 38px;
  width: 100%;
  border-radius: 0;
  border-bottom: 1px solid var(--line-soft);
  font-size: 12.5px;
  text-align: left;
  background: var(--surface);
}
.entry-row:last-child {
  border-bottom: 0;
}
.entry-row:hover {
  background: var(--surface-soft);
}
.folder-row {
  cursor: pointer;
}
.entry-name {
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 8px;
  overflow: hidden;
}
.entry-name svg {
  color: var(--muted);
}
.entry-name strong {
  font-weight: 600;
  color: var(--ink-strong);
  overflow: hidden;
  text-overflow: ellipsis;
}
.entry-name small {
  color: var(--muted-2);
  font-size: 11px;
  flex: none;
}
.mono-name {
  font-family: var(--font-mono);
  font-size: 12px;
  color: var(--ink);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.num {
  text-align: right;
  font-family: var(--font-mono);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
  color: var(--ink-secondary);
  white-space: nowrap;
}
.ratio {
  color: var(--muted-2);
  font-size: 10.5px;
  margin-left: 4px;
}
.muted {
  color: var(--muted-2);
}
.tag {
  display: inline-block;
  padding: 1px 7px;
  border-radius: 5px;
  font-size: 11px;
  font-family: var(--font-mono);
  background: var(--soft);
  color: var(--ink-secondary);
}
.tag.stored {
  background: var(--success-bg);
  color: var(--success);
}
.extract-btn {
  height: 26px;
  padding: 0 8px;
  border-radius: 6px;
  font-size: 11.5px;
  color: var(--ink-secondary);
  border: 1px solid var(--line);
  background: var(--btn-bg);
  gap: 4px;
  white-space: nowrap;
  flex: none;
}
.extract-btn:not(:disabled):hover {
  border-color: var(--btn-hover-border);
  background: var(--btn-hover-bg);
  color: var(--ink-strong);
}
.load-more {
  padding: 12px;
  display: flex;
  justify-content: center;
}
.empty-list {
  padding: 32px 16px;
  text-align: center;
  color: var(--muted-2);
  font-size: 13px;
}
.row-actions {
  display: inline-flex;
  align-items: center;
  justify-content: flex-end;
  justify-self: end;
  gap: 6px;
}
.preview-dialog {
  width: min(840px, 92vw);
  max-height: 86vh;
  padding: 0;
  overflow: hidden;
}
.preview-dialog[open] {
  display: flex;
  flex-direction: column;
}
.preview-shell {
  display: flex;
  flex-direction: column;
  min-height: 0;
  max-height: 86vh;
}
.preview-head {
  padding: 14px 18px;
  border-bottom: 1px solid var(--line-soft);
  flex: none;
}
.preview-title {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.preview-title strong {
  font-size: 14.5px;
  font-weight: 600;
  color: var(--ink-strong);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.preview-tools {
  display: flex;
  align-items: center;
  gap: 6px;
  flex: none;
}
.close-btn {
  width: 30px;
  height: 30px;
  border-radius: 7px;
  color: var(--icon-btn);
}
.close-btn:hover {
  background: var(--soft);
  color: var(--ink-strong);
}
.preview-state {
  padding: 40px 20px;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  color: var(--muted);
}
.preview-notice {
  margin: 10px 18px;
}
.preview-search {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 18px;
  border-bottom: 1px solid var(--line-soft);
  background: var(--surface-soft);
  flex: none;
}
.search-ic {
  color: var(--muted);
  flex: none;
}
.preview-search-input {
  flex: 1 1 200px;
  height: 30px !important;
  font-size: 12.5px !important;
}
.match-count {
  font-family: var(--font-mono);
  font-size: 11.5px;
  font-variant-numeric: tabular-nums;
  color: var(--muted);
  white-space: nowrap;
}
.search-nav {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  flex: none;
}
.nav-hit-btn {
  width: 28px;
  height: 28px;
  border-radius: 6px;
  border: 1px solid var(--line);
  background: var(--btn-bg);
  color: var(--ink-secondary);
}
.nav-hit-btn:not(:disabled):hover {
  border-color: var(--btn-hover-border);
  background: var(--btn-hover-bg);
  color: var(--ink-strong);
}
.preview-code {
  flex: 1;
  min-height: 220px;
  overflow: auto;
  background: var(--surface-2);
  padding: 14px 18px;
}
.preview-code pre {
  position: static;
  margin: 0;
  padding: 0;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  font-family: var(--font-mono);
  font-size: 12.5px;
  line-height: 1.65;
  color: var(--code-ink);
  user-select: text;
}
.preview-code mark.hit {
  background: #facc154d;
  color: inherit;
  border-radius: 3px;
  padding: 0 1px;
}
.preview-code mark.hit.active {
  background: #f59e0b;
  color: #18181b;
  box-shadow: 0 0 0 1px #d97706;
}
:global(:root[data-theme="dark"]) .preview-code mark.hit {
  background: #facc1540;
}
:global(:root[data-theme="dark"]) .preview-code mark.hit.active {
  background: #fbbf24;
  color: #18181b;
}
.preview-image-wrap {
  flex: 1;
  min-height: 220px;
  padding: 24px;
  overflow: auto;
  display: flex;
  align-items: center;
  justify-content: center;
  background: repeating-conic-gradient(var(--surface-soft) 0% 25%, var(--surface) 0% 50%) 50% / 16px 16px;
}
.preview-image-wrap img {
  max-width: 100%;
  max-height: 60vh;
  object-fit: contain;
  border-radius: 6px;
  box-shadow: 0 4px 18px #0000001a;
}
</style>
