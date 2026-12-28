<script setup>
import { computed, nextTick, ref, watch } from "vue";
import { Channel, invoke, isTauri } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { basename } from "./actions";
import { formatBytes, formatSignedBytes } from "./apkBrowse";
import {
  buildDiffAiContext,
  buildDiffMarkdown,
  filterDiffEntries,
} from "./apkDiff";
import { copyText } from "./clipboard";
import { blocks, inline } from "./markdown";
import { estimateTokens, listConfiguredModels, modelName } from "./models";
import DropArt from "./DropArt.vue";
import Icon from "./Icon.vue";
import { useT } from "./i18n";

const props = defineProps({
  dragging: { type: Boolean, default: false },
});
const emit = defineEmits(["busy", "navigate"]);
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

// AI diff risk review state
const aiDialog = ref();
const aiModels = ref([]);
const aiLoadingModels = ref(false);
const aiSelectedKey = ref("");
const aiPrompt = ref("");
const aiDraftSummary = ref("");
const aiSentSummary = ref("");
const aiTurns = ref([]);
const aiStreaming = ref(false);
const aiStreamAnswer = ref("");
const aiStreamQuestion = ref("");
const aiError = ref("");
const aiUsage = ref(null);
const aiFollowup = ref("");
const aiCopied = ref(false);
const aiPanelRef = ref();
let aiCopyTimer;
let aiRunToken = 0;

function openModal(el) {
  const node = el && typeof el.showModal === "function" ? el : el?.value;
  if (node && !node.open) node.showModal();
}
function closeModal(el) {
  const node = el && typeof el.close === "function" ? el : el?.value;
  if (node?.open) node.close();
}

const aiSelectedRow = computed(
  () => aiModels.value.find((r) => r.key === aiSelectedKey.value) || aiModels.value[0] || null,
);

const aiDraftBytes = computed(() => new TextEncoder().encode(aiDraftSummary.value || "").length);
const aiDraftTokens = computed(() => estimateTokens((aiDraftSummary.value || "") + "\n" + (aiPrompt.value || "")));

const aiQuickPrompts = computed(() => [
  { key: "full", label: t("diff.aiPromptFullLabel"), text: t("diff.aiPromptFullText") },
  { key: "perm", label: t("diff.aiPromptPermLabel"), text: t("diff.aiPromptPermText") },
  { key: "size", label: t("diff.aiPromptSizeLabel"), text: t("diff.aiPromptSizeText") },
  { key: "brief", label: t("diff.aiPromptBriefLabel"), text: t("diff.aiPromptBriefText") },
]);

const aiFollowupChips = computed(() => [
  t("diff.aiFollowupPerm"),
  t("diff.aiFollowupSize"),
  t("diff.aiFollowupBrief"),
]);

function modelOptionLabel(row) {
  const name = modelName(row.model);
  const label = row.label || row.id;
  return name.toLowerCase().includes(label.toLowerCase()) ? name : `${name} · ${label}`;
}

function resetAi() {
  if (aiStreaming.value) {
    void stopAi();
  }
  aiTurns.value = [];
  aiStreamAnswer.value = "";
  aiStreamQuestion.value = "";
  aiError.value = "";
  aiUsage.value = null;
  aiFollowup.value = "";
  aiSentSummary.value = "";
}

async function openAiReview() {
  if (!result.value || loading.value) return;
  if (!isTauri()) {
    error.value = t("workspace.desktopOnlyFileError");
    return;
  }
  aiError.value = "";
  aiDraftSummary.value = aiSentSummary.value || buildDiffAiContext(result.value, locale.value);
  if (!aiPrompt.value.trim()) {
    aiPrompt.value = t("diff.aiPromptFullText");
  }
  aiLoadingModels.value = true;
  openModal(aiDialog);
  try {
    const { rows } = await listConfiguredModels();
    aiModels.value = rows;
    if (rows.length && !rows.some((r) => r.key === aiSelectedKey.value)) {
      aiSelectedKey.value = rows[0].key;
    }
  } catch (e) {
    aiError.value = String(e);
  } finally {
    aiLoadingModels.value = false;
  }
}

function goConfigureModels() {
  closeModal(aiDialog);
  emit("navigate", "settings", "models");
}

async function runAiTurn(questionText, summaryText, historyTurns) {
  const row = aiSelectedRow.value;
  if (!row || aiStreaming.value) return;
  const q = String(questionText || "").trim();
  const s = String(summaryText || "").trim();
  if (!q || !s) return;

  const token = ++aiRunToken;
  aiStreaming.value = true;
  aiStreamQuestion.value = q;
  aiStreamAnswer.value = "";
  aiError.value = "";
  emit("busy", true);
  await nextTick();
  aiPanelRef.value?.scrollIntoView({ behavior: "smooth", block: "nearest" });

  try {
    const onChunk = new Channel();
    onChunk.onmessage = (chunk) => {
      if (token !== aiRunToken) return;
      aiStreamAnswer.value += chunk;
    };
    const reply = await invoke("analyze_diff", {
      provider: row.id,
      endpoint: row.endpoint || null,
      model: row.model,
      diffSummary: s,
      history: historyTurns,
      question: q,
      locale: locale.value,
      onChunk,
    });
    if (token !== aiRunToken) return;
    aiTurns.value = [
      ...historyTurns,
      { question: q, answer: reply?.answer || aiStreamAnswer.value },
    ];
    if (reply?.usage) aiUsage.value = reply.usage;
    aiStreamAnswer.value = "";
    aiStreamQuestion.value = "";
  } catch (e) {
    if (token === aiRunToken) {
      aiError.value = String(e);
    }
  } finally {
    if (token === aiRunToken) {
      aiStreaming.value = false;
      emit("busy", false);
    }
  }
}

async function startAiReview() {
  if (!aiSelectedRow.value || !aiPrompt.value.trim() || !aiDraftSummary.value.trim()) return;
  aiSentSummary.value = aiDraftSummary.value.trim();
  const prompt = aiPrompt.value.trim();
  aiTurns.value = [];
  aiUsage.value = null;
  closeModal(aiDialog);
  await runAiTurn(prompt, aiSentSummary.value, []);
}

async function sendFollowup(text = null) {
  const q = String(text ?? aiFollowup.value).trim();
  if (!q || aiStreaming.value || !aiSentSummary.value) return;
  aiFollowup.value = "";
  await runAiTurn(q, aiSentSummary.value, aiTurns.value);
}

async function stopAi() {
  if (!aiStreaming.value) return;
  try {
    await invoke("stop_generation");
  } catch {
    /* ignore */
  }
}

async function copyAiResult() {
  const md = aiTurns.value
    .map((turn) => `### ${turn.question}\n\n${turn.answer}`)
    .join("\n\n---\n\n");
  if (!md) return;
  clearTimeout(aiCopyTimer);
  try {
    await copyText(md);
    aiCopied.value = true;
    aiCopyTimer = setTimeout(() => {
      aiCopied.value = false;
    }, 1500);
  } catch {
    aiError.value = t("resultPanel.copyFailed");
  }
}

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
  resetAi();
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
    const markdown = buildDiffMarkdown(result.value, locale.value, aiTurns.value);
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
    <div v-if="result" class="header-actions">
      <button
        type="button"
        class="secondary"
        :disabled="loading || aiStreaming"
        @click="openAiReview"
      >
        <Icon name="spark" :size="15" />{{ t("diff.aiReviewBtn") }}
      </button>
      <button
        type="button"
        class="secondary"
        :disabled="loading"
        @click="exportReport"
      >
        <Icon name="down" :size="15" />{{ t("diff.exportMarkdown") }}
      </button>
    </div>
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

    <section
      v-if="aiTurns.length || aiStreaming || aiError"
      ref="aiPanelRef"
      class="panel section-card ai-card"
    >
      <div class="row section-head">
        <div class="ai-head-left">
          <h2><Icon name="spark" :size="15" /> {{ t("diff.aiHeading") }}</h2>
          <span v-if="aiSelectedRow" class="ai-pill">{{ modelOptionLabel(aiSelectedRow) }}</span>
          <span v-if="aiUsage" class="ai-pill mono">
            {{ (aiUsage.input + aiUsage.output).toLocaleString() }} Token
          </span>
        </div>
        <div class="ai-head-actions">
          <button
            v-if="aiStreaming"
            type="button"
            class="secondary compact-btn"
            @click="stopAi"
          >
            <Icon name="stop" :size="13" />{{ t("common.stop") }}
          </button>
          <template v-else>
            <button
              v-if="aiTurns.length"
              type="button"
              class="secondary compact-btn"
              @click="copyAiResult"
            >
              <Icon :name="aiCopied ? 'check' : 'copy'" :size="14" />{{
                aiCopied ? t("common.copied") : t("common.copy")
              }}
            </button>
            <button
              type="button"
              class="secondary compact-btn"
              @click="openAiReview"
            >
              {{ t("diff.aiReopenReview") }}
            </button>
            <button
              type="button"
              class="link compact-btn"
              @click="resetAi"
            >
              {{ t("common.clear") }}
            </button>
          </template>
        </div>
      </div>

      <div class="ai-body">
        <p v-if="aiError" class="notice error" role="alert">{{ aiError }}</p>

        <div v-for="(turn, idx) in aiTurns" :key="idx" class="ai-turn">
          <div class="ai-q">{{ turn.question }}</div>
          <div class="ai-md">
            <template v-for="(blk, bi) in blocks(turn.answer)" :key="bi">
              <pre v-if="blk.tag === 'pre'" class="md-pre"><code>{{ blk.text }}</code></pre>
              <table v-else-if="blk.tag === 'table'" class="md-table">
                <thead>
                  <tr>
                    <th v-for="(cell, ci) in blk.rows[0]" :key="ci">
                      <template v-for="(tok, ti) in inline(cell)" :key="ti">
                        <code v-if="tok.tag === 'code'">{{ tok.text }}</code>
                        <strong v-else-if="tok.tag === 'strong'">{{ tok.text }}</strong>
                        <em v-else-if="tok.tag === 'em'">{{ tok.text }}</em>
                        <template v-else>{{ tok.text }}</template>
                      </template>
                    </th>
                  </tr>
                </thead>
                <tbody>
                  <tr v-for="(r, ri) in blk.rows.slice(1)" :key="ri">
                    <td v-for="(cell, ci) in r" :key="ci">
                      <template v-for="(tok, ti) in inline(cell)" :key="ti">
                        <code v-if="tok.tag === 'code'">{{ tok.text }}</code>
                        <strong v-else-if="tok.tag === 'strong'">{{ tok.text }}</strong>
                        <em v-else-if="tok.tag === 'em'">{{ tok.text }}</em>
                        <template v-else>{{ tok.text }}</template>
                      </template>
                    </td>
                  </tr>
                </tbody>
              </table>
              <ul v-else-if="blk.tag === 'ul'">
                <li v-for="(li, lii) in blk.items" :key="lii">
                  <template v-for="(tok, ti) in inline(li)" :key="ti">
                    <code v-if="tok.tag === 'code'">{{ tok.text }}</code>
                    <strong v-else-if="tok.tag === 'strong'">{{ tok.text }}</strong>
                    <em v-else-if="tok.tag === 'em'">{{ tok.text }}</em>
                    <template v-else>{{ tok.text }}</template>
                  </template>
                </li>
              </ul>
              <ol v-else-if="blk.tag === 'ol'">
                <li v-for="(li, lii) in blk.items" :key="lii">
                  <template v-for="(tok, ti) in inline(li)" :key="ti">
                    <code v-if="tok.tag === 'code'">{{ tok.text }}</code>
                    <strong v-else-if="tok.tag === 'strong'">{{ tok.text }}</strong>
                    <em v-else-if="tok.tag === 'em'">{{ tok.text }}</em>
                    <template v-else>{{ tok.text }}</template>
                  </template>
                </li>
              </ol>
              <blockquote v-else-if="blk.tag === 'blockquote'">{{ blk.text }}</blockquote>
              <hr v-else-if="blk.tag === 'hr'" />
              <component :is="blk.tag" v-else>
                <template v-for="(tok, ti) in inline(blk.text)" :key="ti">
                  <code v-if="tok.tag === 'code'">{{ tok.text }}</code>
                  <strong v-else-if="tok.tag === 'strong'">{{ tok.text }}</strong>
                  <em v-else-if="tok.tag === 'em'">{{ tok.text }}</em>
                  <template v-else>{{ tok.text }}</template>
                </template>
              </component>
            </template>
          </div>
        </div>

        <div v-if="aiStreaming" class="ai-turn">
          <div class="ai-q">{{ aiStreamQuestion }}</div>
          <div v-if="aiStreamAnswer" class="ai-md">
            <template v-for="(blk, bi) in blocks(aiStreamAnswer)" :key="bi">
              <pre v-if="blk.tag === 'pre'" class="md-pre"><code>{{ blk.text }}</code></pre>
              <ul v-else-if="blk.tag === 'ul'">
                <li v-for="(li, lii) in blk.items" :key="lii">{{ li }}</li>
              </ul>
              <ol v-else-if="blk.tag === 'ol'">
                <li v-for="(li, lii) in blk.items" :key="lii">{{ li }}</li>
              </ol>
              <component :is="blk.tag" v-else>
                <template v-for="(tok, ti) in inline(blk.text)" :key="ti">
                  <code v-if="tok.tag === 'code'">{{ tok.text }}</code>
                  <strong v-else-if="tok.tag === 'strong'">{{ tok.text }}</strong>
                  <em v-else-if="tok.tag === 'em'">{{ tok.text }}</em>
                  <template v-else>{{ tok.text }}</template>
                </template>
              </component>
            </template>
          </div>
          <p v-else class="hint">{{ t("diff.aiStreaming") }}</p>
        </div>

        <div v-if="aiTurns.length && !aiStreaming" class="ai-followup">
          <div class="ai-chips">
            <button
              v-for="chip in aiFollowupChips"
              :key="chip"
              type="button"
              class="pill"
              @click="sendFollowup(chip)"
            >
              {{ chip }}
            </button>
          </div>
          <form class="ai-followup-form" @submit.prevent="sendFollowup()">
            <input
              v-model="aiFollowup"
              type="text"
              :placeholder="t('diff.aiFollowupPlaceholder')"
              :aria-label="t('diff.aiFollowupPlaceholder')"
            />
            <button
              type="submit"
              class="primary compact-btn"
              :disabled="!aiFollowup.trim()"
            >
              {{ t("chat.send") }}
            </button>
          </form>
        </div>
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

  <dialog ref="aiDialog" class="ai-review-dialog" aria-labelledby="diff-ai-title">
    <div class="ai-dialog-body">
      <div class="row ai-dialog-head">
        <h2 id="diff-ai-title">{{ t("diff.aiDialogTitle") }}</h2>
        <button
          type="button"
          class="icon-close"
          :aria-label="t('common.close')"
          @click="closeModal(aiDialog)"
        >
          <Icon name="close" :size="16" />
        </button>
      </div>

      <p v-if="aiLoadingModels" class="hint">{{ t("models.loading") }}</p>

      <div v-else-if="!aiModels.length" class="ai-empty-models">
        <p>{{ t("diff.aiNoModelDesc") }}</p>
        <div class="buttons">
          <button type="button" class="secondary" @click="closeModal(aiDialog)">
            {{ t("common.cancel") }}
          </button>
          <button type="button" class="primary" @click="goConfigureModels">
            {{ t("diff.aiConfigureModel") }} <Icon name="arrow" :size="14" />
          </button>
        </div>
      </div>

      <template v-else>
        <div class="ai-field">
          <label for="diff-ai-model">{{ t("diff.aiModelLabel") }}</label>
          <select id="diff-ai-model" v-model="aiSelectedKey">
            <option v-for="row in aiModels" :key="row.key" :value="row.key">
              {{ modelOptionLabel(row) }}
            </option>
          </select>
        </div>

        <div class="ai-field">
          <label for="diff-ai-prompt">{{ t("diff.aiQuestionLabel") }}</label>
          <div class="ai-chips">
            <button
              v-for="item in aiQuickPrompts"
              :key="item.key"
              type="button"
              class="pill"
              :class="{ active: aiPrompt === item.text }"
              @click="aiPrompt = item.text"
            >
              {{ item.label }}
            </button>
          </div>
          <input
            id="diff-ai-prompt"
            v-model="aiPrompt"
            type="text"
            :placeholder="t('diff.aiQuestionPlaceholder')"
          />
        </div>

        <div class="ai-field">
          <div class="row">
            <label for="diff-ai-summary">{{ t("diff.aiSummaryLabel") }}</label>
            <span class="hint mono">
              {{ formatBytes(aiDraftBytes) }} · ~{{ aiDraftTokens.toLocaleString() }} Token
            </span>
          </div>
          <textarea
            id="diff-ai-summary"
            v-model="aiDraftSummary"
            rows="9"
            class="ai-summary-textarea"
          ></textarea>
        </div>

        <p class="ai-privacy-note">
          <Icon name="verify" :size="14" />
          <span>
            {{
              aiSelectedRow?.isLocal
                ? t("diff.aiPrivacyLocal", { label: aiSelectedRow.label })
                : t("diff.aiPrivacyRemote", { label: aiSelectedRow?.label || "" })
            }}
          </span>
        </p>

        <div class="buttons">
          <button type="button" class="secondary" @click="closeModal(aiDialog)">
            {{ t("common.cancel") }}
          </button>
          <button
            type="button"
            class="primary"
            :disabled="!aiPrompt.trim() || !aiDraftSummary.trim()"
            @click="startAiReview"
          >
            <Icon name="spark" :size="14" />{{ t("diff.aiConfirmSend") }}
          </button>
        </div>
      </template>
    </div>
  </dialog>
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

.header-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: none;
  flex-wrap: nowrap;
}
.ai-card .section-head {
  gap: 10px;
  flex-wrap: wrap;
  padding: 10px 18px;
}
.ai-head-left {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.ai-head-left h2 {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}
.ai-head-actions {
  display: flex;
  align-items: center;
  gap: 6px;
}
.ai-pill {
  padding: 2px 8px;
  border-radius: 999px;
  background: var(--soft);
  color: var(--ink-secondary);
  font-size: 11.5px;
}
.ai-body {
  padding: 16px 18px;
  display: flex;
  flex-direction: column;
  gap: 14px;
}
.ai-turn {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding-bottom: 14px;
  border-bottom: 1px solid var(--line-soft);
}
.ai-turn:last-of-type {
  padding-bottom: 0;
  border-bottom: 0;
}
.ai-q {
  align-self: flex-start;
  padding: 7px 12px;
  border-radius: 10px;
  background: var(--bubble-bg);
  color: var(--bubble-ink);
  font-size: 13px;
  font-weight: 500;
}
.ai-md {
  font-size: 13.5px;
  line-height: 1.72;
  color: var(--ink);
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.ai-md :is(h3, h4, h5, h6) {
  margin: 6px 0 2px;
  font-size: 14px;
  font-weight: 600;
  color: var(--ink-strong);
}
.ai-md p,
.ai-md ul,
.ai-md ol {
  margin: 0;
}
.ai-md ul,
.ai-md ol {
  padding-left: 20px;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.ai-md code {
  padding: 1px 5px;
  border-radius: 5px;
  background: var(--inline-code-bg);
  color: var(--inline-code-ink);
  font-family: var(--font-mono);
  font-size: 12px;
}
.ai-md .md-pre {
  margin: 0;
  padding: 10px 12px;
  border-radius: 9px;
  background: var(--surface-2);
  border: 1px solid var(--line-soft);
  overflow: auto;
  font-size: 12px;
}
.ai-md .md-pre code {
  padding: 0;
  background: transparent;
}
.ai-md .md-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 12.5px;
}
.ai-md .md-table th,
.ai-md .md-table td {
  padding: 6px 10px;
  border: 1px solid var(--line-soft);
  text-align: left;
}
.ai-md .md-table th {
  background: var(--surface-2);
  font-weight: 600;
}
.ai-md blockquote {
  margin: 0;
  padding: 4px 12px;
  border-left: 3px solid var(--quote-border);
  color: var(--quote-ink);
}
.ai-followup {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding-top: 10px;
  border-top: 1px solid var(--line-soft);
}
.ai-chips {
  display: flex;
  gap: 6px;
  flex-wrap: wrap;
}
.ai-followup-form {
  display: flex;
  gap: 8px;
}
.ai-followup-form input {
  flex: 1;
}
.ai-review-dialog {
  width: min(640px, 92vw);
}
.ai-dialog-body {
  display: flex;
  flex-direction: column;
  gap: 14px;
}
.ai-dialog-head {
  align-items: center;
}
.icon-close {
  width: 28px;
  height: 28px;
  padding: 0;
  border: 0;
  border-radius: 7px;
  background: transparent;
  color: var(--icon-btn);
}
.icon-close:hover {
  background: var(--soft);
  color: var(--ink-strong);
}
.ai-field {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.ai-field label {
  font-size: 12.5px;
  font-weight: 500;
  color: var(--ink-secondary);
}
.ai-summary-textarea {
  font-family: var(--font-mono);
  font-size: 12px;
  line-height: 1.55;
  resize: vertical;
  min-height: 140px;
}
.ai-privacy-note {
  display: flex;
  align-items: flex-start;
  gap: 6px;
  margin: 0;
  font-size: 12px;
  line-height: 1.5;
  color: var(--muted);
}
.ai-empty-models {
  display: flex;
  flex-direction: column;
  gap: 14px;
  font-size: 13.5px;
  line-height: 1.6;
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
