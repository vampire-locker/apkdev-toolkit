<script setup>
import { computed, nextTick, onMounted, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import {
  configuredModels,
  endpointAccount,
  isLocalRow,
  modelName,
  normalizeEndpoint,
  rowEndpoint,
  rowKey,
  rowLabel,
  savedModels,
  saveModels,
  validModelId,
} from "./models";
import { useT } from "./i18n";
import Icon from "./Icon.vue";
import AboutSettings from "./AboutSettings.vue";
import AppearanceSettings from "./AppearanceSettings.vue";
import PrivacySettings from "./PrivacySettings.vue";

const props = defineProps({
  resolvedTheme: { type: String, default: "light" },
  resolvedLocale: { type: String, default: "zh-CN" },
});
const section = defineModel("section", { type: String, default: "appearance" });
const theme = defineModel("theme", { type: String, default: "system" });
const localePref = defineModel("locale", { type: String, default: "system" });
const emit = defineEmits(["busy", "back"]);
const { t } = useT();

const providers = ref([]);
const rows = ref([]);
const savedAccounts = ref(new Set());
const ready = ref(false);
const busy = ref(false);
const testing = ref("");
const fetchingModels = ref(false);
const fetchedModels = ref([]);
const notice = ref(null);
const editor = ref();
const confirmDelete = ref();
const confirmSwitch = ref();
const editing = ref(-1);
const removing = ref(-1);
const pendingDefault = ref(-1);
const id = ref("");
const model = ref("");
const endpointInput = ref("");
const apiKey = ref("");
const visible = ref(false);

const providerFor = (key) => providers.value.find((p) => p.id === key);
const selected = computed(() => providerFor(id.value));
const primaryRow = computed(() => rows.value[0] || null);
const primary = computed(() => {
  if (!primaryRow.value) return null;
  const base = providerFor(primaryRow.value.id);
  if (!base) return null;
  return {
    ...base,
    label: rowLabel(primaryRow.value, base),
    endpoint: rowEndpoint(primaryRow.value, base),
    isLocal: isLocalRow(primaryRow.value, base),
  };
});

const normalizedInput = computed(() => {
  if (!selected.value) return null;
  if (!selected.value.customEndpoint) {
    return {
      endpoint: selected.value.endpoint,
      origin: selected.value.endpoint.replace(/\/(chat\/completions|messages)$/, ""),
      isLocal: false,
    };
  }
  return normalizeEndpoint(endpointInput.value || selected.value.endpoint);
});

const providerGroupOrder = ["china", "global", "local"];
const groupedProviders = computed(() =>
  providerGroupOrder
    .map((group) => ({
      group,
      items: providers.value.filter((p) => (p.group || "local") === group),
    }))
    .filter((entry) => entry.items.length > 0),
);

function vendorOptionLabel(p) {
  const key = `models.vendors.${p.id}`;
  const localized = t(key);
  return localized === key ? p.label : localized;
}

function vendorRowLabel(row) {
  const base = providerFor(row.id);
  if (!base) return row.id;
  if (base.customEndpoint) return rowLabel(row, base);
  return vendorOptionLabel(base);
}

const editorEndpoint = computed(() =>
  selected.value?.customEndpoint ? normalizedInput.value?.endpoint || "" : "",
);

const editorAccount = computed(() => {
  if (!selected.value) return "";
  if (!selected.value.customEndpoint) return selected.value.id;
  return normalizedInput.value ? `endpoint:${normalizedInput.value.origin}` : "";
});

const editorIsLocal = computed(() => Boolean(normalizedInput.value?.isLocal));

const available = computed(() =>
  providers.value.filter(
    (p) =>
      p.allowCustomModel ||
      p.customEndpoint ||
      p.models.some((m) => !exists(p.id, m, "")),
  ),
);

const current = computed(() => rows.value[removing.value]);
const switchTarget = computed(() => {
  if (pendingDefault.value <= 0) return null;
  const row = rows.value[pendingDefault.value];
  if (!row) return null;
  const base = providerFor(row.id);
  return {
    row,
    label: rowLabel(row, base),
    endpoint: rowEndpoint(row, base),
    isLocal: isLocalRow(row, base),
  };
});

const lastKey = computed(() => {
  if (!current.value) return false;
  const base = providerFor(current.value.id);
  const acc = endpointAccount(current.value, base);
  if (!savedAccounts.value.has(acc)) return false;
  return !hasOtherAccount(acc, removing.value);
});

const usesSavedKey = computed(
  () => !!editorAccount.value && savedAccounts.value.has(editorAccount.value),
);

const endpointInvalid = computed(
  () => !!selected.value?.customEndpoint && !normalizedInput.value,
);

const canFetchModels = computed(() => {
  if (busy.value || !selected.value || endpointInvalid.value) return false;
  return editorIsLocal.value || !!apiKey.value.trim() || usesSavedKey.value;
});

const suggestedModels = computed(() => {
  if (fetchedModels.value.length) return fetchedModels.value;
  return selected.value?.models || [];
});

const valid = computed(() => {
  if (!selected.value) return false;
  const cleanModel = model.value.trim();
  if (selected.value.allowCustomModel) {
    if (!validModelId(cleanModel)) return false;
  } else if (!selected.value.models.includes(cleanModel)) {
    return false;
  }
  if (selected.value.customEndpoint && !normalizedInput.value) return false;
  if (exists(id.value, cleanModel, editorEndpoint.value, editing.value)) {
    return false;
  }
  return editorIsLocal.value || !!apiKey.value.trim() || usesSavedKey.value;
});

function exists(key, name, endpoint = "", except = -1) {
  return rows.value.some(
    (r, i) =>
      i !== except &&
      r.id === key &&
      r.model === name &&
      (r.endpoint || "") === (endpoint || ""),
  );
}

function hasOtherAccount(account, except) {
  return rows.value.some(
    (r, i) => i !== except && endpointAccount(r, providerFor(r.id)) === account,
  );
}

function feedback(where, text, error = false) {
  notice.value = { where, text, error };
}

async function perform(where, task) {
  if (busy.value) return;
  busy.value = true;
  emit("busy", true);
  notice.value = null;
  try {
    await task();
  } catch (e) {
    feedback(where, String(e), true);
  } finally {
    busy.value = false;
    emit("busy", false);
  }
}

async function checkAccounts(registered, saved) {
  const checked = new Set();
  const present = new Set();
  for (const p of registered) {
    if (!p.customEndpoint) {
      checked.add(p.id);
      if (await invoke("has_api_key", { id: p.id })) present.add(p.id);
    }
  }
  for (const row of saved) {
    const p = registered.find((item) => item.id === row.id);
    if (!p?.customEndpoint) continue;
    const acc = endpointAccount(row, p);
    if (checked.has(acc)) continue;
    checked.add(acc);
    try {
      if (await invoke("has_api_key", { id: row.id, endpoint: row.endpoint })) {
        present.add(acc);
      }
    } catch {
      /* Ignore invalid custom endpoints */
    }
  }
  return present;
}

function load() {
  perform("page", async () => {
    const registered = await invoke("model_providers");
    const saved = savedModels(registered);
    const present = await checkAccounts(registered, saved);
    providers.value = registered;
    savedAccounts.value = present;
    rows.value = configuredModels(registered, saved, [...present]);
    if (JSON.stringify(saved) !== JSON.stringify(rows.value)) {
      saveModels(rows.value);
    }
    ready.value = true;
  });
}
onMounted(load);

watch(
  () => [id.value, editorEndpoint.value],
  async ([pid, ep]) => {
    if (!editor.value?.open || !pid || !selected.value?.customEndpoint || !ep) {
      return;
    }
    const acc = editorAccount.value;
    if (!acc || savedAccounts.value.has(acc)) return;
    try {
      const has = await invoke("has_api_key", { id: pid, endpoint: ep });
      if (has) {
        const next = new Set(savedAccounts.value);
        next.add(acc);
        savedAccounts.value = next;
      }
    } catch {
      /* Keep current savedAccounts */
    }
  },
);

function persist(next) {
  saveModels(next);
  rows.value = next;
}

function applyDefault(index) {
  const next = rows.value.slice();
  next.unshift(...next.splice(index, 1));
  perform("page", () => {
    persist(next);
    feedback(
      "page",
      t("models.setDefaultFeedback", { name: modelName(next[0].model) }),
    );
  });
}

function requestDefault(index) {
  if (busy.value || index <= 0) return;
  const target = rows.value[index];
  const currentPrimary = rows.value[0];
  const currentEndpoint = currentPrimary
    ? rowEndpoint(currentPrimary, providerFor(currentPrimary.id))
    : "";
  const targetEndpoint = rowEndpoint(target, providerFor(target.id));
  if (currentEndpoint && targetEndpoint && currentEndpoint !== targetEndpoint) {
    pendingDefault.value = index;
    openDialog(confirmSwitch);
    return;
  }
  applyDefault(index);
}

function confirmDefaultSwitch() {
  const idx = pendingDefault.value;
  pendingDefault.value = -1;
  confirmSwitch.value.close();
  if (idx > 0) applyDefault(idx);
}

function cancelDefaultSwitch() {
  pendingDefault.value = -1;
  confirmSwitch.value.close();
}

function clearKey() {
  visible.value = false;
  apiKey.value = "";
}

function openDialog(target) {
  const el = target && typeof target.showModal === "function" ? target : target?.value;
  if (!el || el.open) return;
  el.showModal();
  nextTick(() => el.focus({ preventScroll: true }));
}

function changeProvider() {
  notice.value = null;
  fetchedModels.value = [];
  clearKey();
  const p = selected.value;
  if (!p) return;
  endpointInput.value = p.customEndpoint ? p.endpoint : "";
  if (p.models.length) {
    model.value =
      p.models.find((m) => !exists(id.value, m, endpointInput.value, editing.value)) ||
      p.models[0];
  } else {
    model.value = "";
  }
}

function showEditor(index = -1) {
  if (busy.value || (index < 0 && !available.value.length)) return;
  editing.value = index;
  id.value = rows.value[index]?.id ?? available.value[0].id;
  changeProvider();
  if (index >= 0) {
    model.value = rows.value[index].model;
    endpointInput.value = rows.value[index].endpoint || selected.value?.endpoint || "";
  }
  openDialog(editor);
}

function closeEditor() {
  clearKey();
  fetchedModels.value = [];
  editing.value = -1;
  if (notice.value?.where === "editor") notice.value = null;
}

function fetchModels() {
  if (!canFetchModels.value) return;
  const key = apiKey.value.trim() || null;
  const ep = editorEndpoint.value || null;
  const label = selected.value ? vendorOptionLabel(selected.value) : id.value;
  perform("editor", async () => {
    fetchingModels.value = true;
    try {
      const list = await invoke("fetch_provider_models", {
        id: id.value,
        key,
        endpoint: ep,
        locale: props.resolvedLocale,
      });
      fetchedModels.value = Array.isArray(list) ? list : [];
      if (fetchedModels.value.length && !model.value.trim()) {
        model.value =
          fetchedModels.value.find(
            (m) => !exists(id.value, m, editorEndpoint.value, editing.value),
          ) || fetchedModels.value[0];
      }
      feedback(
        "editor",
        t("models.fetchedFeedback", {
          label,
          count: fetchedModels.value.length,
        }),
      );
    } finally {
      fetchingModels.value = false;
    }
  });
}

function openDocs() {
  perform("editor", () => invoke("open_model_docs", { id: id.value }));
}

function test(row = null) {
  const where = row ? "page" : "editor";
  const target = row || {
    id: id.value,
    model: model.value.trim(),
    endpoint: editorEndpoint.value,
  };
  const key = row ? null : apiKey.value.trim() || null;
  perform(where, async () => {
    testing.value = row ? rowKey(row) : "editor";
    try {
      const ms = await invoke("test_model_connection", {
        id: target.id,
        model: target.model,
        key,
        endpoint: target.endpoint || null,
        locale: props.resolvedLocale,
      });
      const local = isLocalRow(target, providerFor(target.id));
      feedback(
        where,
        t("models.testSuccess", { name: modelName(target.model), ms }) +
          (key
            ? t("models.testUnsavedKey")
            : local && !savedAccounts.value.has(endpointAccount(target, providerFor(target.id)))
              ? t("models.testLocalNoKey")
              : t("models.testSavedKey")),
      );
    } finally {
      testing.value = "";
    }
  });
}

function save() {
  if (!valid.value) return;
  perform("editor", async () => {
    const next = rows.value.slice();
    const cleanModel = model.value.trim();
    const ep = editorEndpoint.value;
    const row = ep
      ? { id: id.value, model: cleanModel, endpoint: ep }
      : { id: id.value, model: cleanModel };
    const adding = editing.value < 0;
    if (adding) next.push(row);
    else next[editing.value] = row;
    const key = apiKey.value.trim();
    if (key) {
      await invoke("update_api_key", {
        id: row.id,
        key,
        endpoint: ep || null,
        locale: props.resolvedLocale,
      });
      const updated = new Set(savedAccounts.value);
      updated.add(endpointAccount(row, providerFor(row.id)));
      savedAccounts.value = updated;
    }
    persist(next);
    editor.value.close();
    feedback(
      "page",
      adding
        ? t("models.addedFeedback", { name: modelName(row.model) })
        : t("models.savedFeedback", { name: modelName(row.model) }),
    );
  });
}

function askDelete(index) {
  removing.value = index;
  notice.value = null;
  openDialog(confirmDelete);
}

function remove() {
  perform("delete", async () => {
    const row = current.value;
    const acc = endpointAccount(row, providerFor(row.id));
    const next = rows.value.filter((_, i) => i !== removing.value);
    if (lastKey.value) {
      await invoke("update_api_key", {
        id: row.id,
        key: null,
        endpoint: row.endpoint || null,
        locale: props.resolvedLocale,
      });
      const updated = new Set(savedAccounts.value);
      updated.delete(acc);
      savedAccounts.value = updated;
    }
    persist(next);
    confirmDelete.value.close();
    feedback(
      "page",
      t("models.deletedFeedback", { name: modelName(row.model) }),
    );
  });
}
</script>

<template>
  <header>
    <h1>{{ t("settings.title") }}</h1>
    <button
      v-if="section !== 'appearance'"
      class="secondary"
      :disabled="busy"
      @click="emit('back')"
    >
      {{ t("settings.backToLogs") }} <Icon name="arrow" :size="15" />
    </button>
  </header>
  <div class="sections" role="group" :aria-label="t('settings.categoriesLabel')">
    <button
      :aria-pressed="section === 'appearance'"
      :disabled="busy"
      @click="section = 'appearance'"
    >
      <Icon name="palette" :size="16" />{{ t("settings.general") }}
    </button>
    <button
      :aria-pressed="section === 'models'"
      :disabled="busy"
      @click="section = 'models'"
    >
      <Icon name="layers" :size="16" />{{ t("settings.models") }}
    </button>
    <button
      :aria-pressed="section === 'privacy'"
      :disabled="busy"
      @click="section = 'privacy'"
    >
      <Icon name="verify" :size="16" />{{ t("settings.privacy") }}
    </button>
    <button
      :aria-pressed="section === 'about'"
      :disabled="busy"
      @click="section = 'about'"
    >
      <Icon name="info" :size="16" />{{ t("settings.about") }}
    </button>
  </div>

  <AppearanceSettings
    v-if="section === 'appearance'"
    v-model:theme="theme"
    v-model:locale="localePref"
    :resolved-theme="resolvedTheme"
    :resolved-locale="resolvedLocale"
  />
  <AboutSettings
    v-else-if="section === 'about'"
    :theme="theme"
    :resolved-theme="resolvedTheme"
    :locale-pref="localePref"
    :resolved-locale="resolvedLocale"
    @open-proxy="section = 'appearance'"
  />
  <template v-else-if="section === 'models'">
    <section class="panel model-card">
      <div class="row">
        <div>
          <h2>{{ t("models.myModels") }}</h2>
          <p>{{ t("models.myModelsDesc") }}</p>
        </div>
        <button
          v-if="!ready || available.length"
          class="secondary add"
          :disabled="busy || !ready"
          @click="showEditor()"
        >
          <Icon name="plus" :size="16" />{{ t("models.addModel") }}
        </button>
        <span v-else class="ready"
          ><Icon name="check" :size="14" />{{ t("models.allAdded") }}</span
        >
      </div>
      <div v-if="!ready" class="empty">
        <span v-if="busy">{{ t("models.loading") }}</span>
        <button v-else class="link" @click="load">
          {{ t("models.reload") }}
        </button>
      </div>
      <div v-else-if="!rows.length" class="empty">
        <Icon name="spark" :size="23" />
        <div>
          <strong>{{ t("models.emptyTitle") }}</strong>
          <p>{{ t("models.emptyDesc") }}</p>
        </div>
      </div>
      <div
        v-for="(row, i) in rows"
        :key="rowKey(row)"
        class="row model-row"
      >
        <div class="identity">
          <span class="model-symbol"><Icon name="spark" :size="18" /></span>
          <strong :title="row.model">{{ modelName(row.model) }}</strong>
          <span class="vendor">{{ vendorRowLabel(row) }}</span>
          <span
            v-if="isLocalRow(row, providerFor(row.id))"
            class="badge local"
            >{{ t("models.localBadge") }}</span
          >
          <span v-if="i === 0" class="badge">{{
            t("models.defaultBadge")
          }}</span>
        </div>
        <div class="tools">
          <button
            class="icon-action"
            :disabled="busy"
            :aria-label="
              t('models.editModelLabel', { name: modelName(row.model) })
            "
            :title="t('models.editModel')"
            @click="showEditor(i)"
          >
            <Icon name="edit" :size="17" />
          </button>
          <button
            class="icon-action"
            :disabled="busy"
            :aria-label="
              t('models.testConnectionLabel', { name: modelName(row.model) })
            "
            :title="t('models.testConnection')"
            @click="test(row)"
          >
            <Icon
              :name="testing === rowKey(row) ? 'refresh' : 'link'"
              :class="{ spin: testing === rowKey(row) }"
              :size="17"
            />
          </button>
          <button
            class="icon-action danger"
            :disabled="busy"
            :aria-label="
              t('models.deleteModelLabel', { name: modelName(row.model) })
            "
            :title="t('models.deleteModel')"
            @click="askDelete(i)"
          >
            <Icon name="trash" :size="17" />
          </button>
        </div>
      </div>
      <p v-if="rows.length" class="test-note">
        {{ t("models.testNote") }}
      </p>
      <p
        v-if="notice?.where === 'page'"
        class="notice"
        :class="{ error: notice.error }"
        :role="notice.error ? 'alert' : 'status'"
      >
        {{ notice.text }}
      </p>
    </section>

    <section class="panel model-card">
      <h2>{{ t("models.defaultModelHeading") }}</h2>
      <p>{{ t("models.defaultModelDesc") }}</p>
      <div class="row default-row">
        <label for="default-model">{{ t("models.selectModel") }}</label>
        <select
          id="default-model"
          :value="rows.length ? 0 : -1"
          :disabled="!rows.length || busy"
          @change="requestDefault(Number($event.target.value))"
        >
          <option v-if="!rows.length" :value="-1">
            {{ t("models.addModelFirst") }}
          </option>
          <option v-for="(row, i) in rows" :key="rowKey(row)" :value="i">
            {{ modelName(row.model) }} ·
            {{ vendorRowLabel(row) }}
          </option>
        </select>
      </div>
      <details v-if="primary">
        <summary>{{ t("models.dataScopeSummary") }}</summary>
        <p>
          {{
            primary.isLocal
              ? t("models.dataScopeLocalDesc", { label: primary.label })
              : t("models.dataScopeDesc", { label: primary.label })
          }}
        </p>
        <p class="endpoint">{{ primary.endpoint }}</p>
      </details>
    </section>
  </template>
  <div v-show="section === 'privacy'" class="privacy-section">
    <PrivacySettings />
  </div>

  <dialog
    ref="editor"
    tabindex="-1"
    class="editor"
    aria-labelledby="model-editor-title"
    @cancel="busy && $event.preventDefault()"
    @close="closeEditor"
  >
    <form @submit.prevent="save">
      <div class="row">
        <h2 id="model-editor-title">
          {{
            editing < 0
              ? t("models.editorAddTitle")
              : t("models.editorEditTitle")
          }}
        </h2>
        <button
          type="button"
          class="icon-action"
          :aria-label="t('common.close')"
          :disabled="busy"
          @click="editor.close()"
        >
          <Icon name="close" />
        </button>
      </div>
      <fieldset v-if="selected" :disabled="busy">
        <div class="row field-label">
          <label for="vendor"
            >{{ t("models.providerLabel") }}
            <span>{{
              selected.protocol === "anthropic"
                ? t("models.providerAnthropic")
                : t("models.providerCompat")
            }}</span></label
          >
          <button class="link" type="button" @click="openDocs">
            {{ t("models.viewDocs") }} <Icon name="external" :size="14" />
          </button>
        </div>
        <select
          v-model="id"
          id="vendor"
          :disabled="editing >= 0"
          @change="changeProvider"
        >
          <optgroup
            v-for="section in groupedProviders"
            :key="section.group"
            :label="t('models.groups.' + section.group)"
          >
            <option
              v-for="p in section.items"
              :key="p.id"
              :value="p.id"
              :disabled="editing < 0 && !available.includes(p)"
            >
              {{ vendorOptionLabel(p) }}
            </option>
          </optgroup>
        </select>

        <template v-if="selected.customEndpoint">
          <label class="field-label" for="endpoint-url"
            >{{ t("models.endpointLabel") }}
            <span>{{
              editorIsLocal
                ? t("models.endpointLocalTag")
                : t("models.endpointRemoteTag")
            }}</span></label
          >
          <input
            id="endpoint-url"
            v-model="endpointInput"
            type="url"
            spellcheck="false"
            autocapitalize="off"
            autocomplete="off"
            :placeholder="
              selected.id === 'ollama'
                ? 'http://127.0.0.1:11434/v1'
                : selected.id === 'lmstudio'
                  ? 'http://127.0.0.1:1234/v1'
                  : 'https://api.example.com/v1'
            "
            @input="notice = null; fetchedModels = []"
          />
          <p v-if="endpointInput.trim() && endpointInvalid" class="key-warning">
            {{ t("models.endpointInvalidHint") }}
          </p>
        </template>

        <label class="field-label" for="key"
          >API Key
          <span v-if="usesSavedKey">{{ t("models.apiKeySaved") }}</span>
          <span v-else-if="editorIsLocal">{{
            t("models.apiKeyOptionalLocal")
          }}</span></label
        >
        <div class="key-row">
          <div class="secret">
            <input
              id="key"
              v-model="apiKey"
              :type="visible ? 'text' : 'password'"
              spellcheck="false"
              autocapitalize="off"
              autocomplete="off"
              :placeholder="
                usesSavedKey
                  ? t('models.apiKeyKeepPlaceholder')
                  : editorIsLocal
                    ? t('models.apiKeyLocalPlaceholder')
                    : t('models.apiKeyInputPlaceholder')
              "
              @input="notice = null"
            />
            <button
              type="button"
              class="icon-action"
              :disabled="!apiKey"
              :aria-label="
                visible ? t('models.hideNewKey') : t('models.showNewKey')
              "
              :title="visible ? t('models.hideNewKey') : t('models.showNewKey')"
              @click="visible = !visible"
            >
              <Icon :name="visible ? 'eye' : 'hidden'" :size="16" />
            </button>
          </div>
          <button
            type="button"
            class="secondary"
            :disabled="!valid"
            @click="test()"
          >
            <Icon
              v-if="testing === 'editor'"
              name="refresh"
              class="spin"
              :size="14"
            />
            {{
              testing === "editor"
                ? t("models.testing")
                : t("models.testConnection")
            }}
          </button>
        </div>
        <p v-if="usesSavedKey && apiKey.trim()" class="key-warning">
          {{ t("models.keyReplaceWarning", { label: selected.label }) }}
        </p>

        <div class="row field-label">
          <label for="model-name">{{ t("models.modelNameLabel") }}</label>
          <span v-if="fetchedModels.length" class="fetched-pill">
            {{ t("models.fetchedCount", { count: fetchedModels.length }) }}
          </span>
        </div>
        <template v-if="selected.allowCustomModel">
          <div class="key-row">
            <input
              id="model-name"
              v-model="model"
              type="text"
              list="model-suggestions"
              spellcheck="false"
              autocapitalize="off"
              autocomplete="off"
              :placeholder="t('models.modelIdPlaceholder')"
              @input="notice = null"
            />
            <button
              type="button"
              class="secondary fetch-btn"
              :disabled="!canFetchModels"
              :title="t('models.fetchModelsTitle')"
              @click="fetchModels"
            >
              <Icon
                :name="fetchingModels ? 'refresh' : 'down'"
                :class="{ spin: fetchingModels }"
                :size="14"
              />
              {{
                fetchingModels
                  ? t("models.fetchingModels")
                  : t("models.fetchModels")
              }}
            </button>
          </div>
          <datalist id="model-suggestions">
            <option v-for="name in suggestedModels" :key="name" :value="name" />
          </datalist>
          <select
            v-if="fetchedModels.length"
            class="fetched-select"
            :aria-label="t('models.fetchedSelectPlaceholder', { count: fetchedModels.length })"
            :value="fetchedModels.includes(model.trim()) ? model.trim() : ''"
            @change="if ($event.target.value) { model = $event.target.value; notice = null; }"
          >
            <option value="">
              {{ t("models.fetchedSelectPlaceholder", { count: fetchedModels.length }) }}
            </option>
            <option
              v-for="name in fetchedModels"
              :key="name"
              :value="name"
              :disabled="exists(id, name, editorEndpoint, editing)"
            >
              {{ modelName(name)
              }}{{ exists(id, name, editorEndpoint, editing) ? t("models.addedSuffix") : "" }}
            </option>
          </select>
        </template>
        <select v-else id="model-name" v-model="model" @change="notice = null">
          <option
            v-for="name in selected.models"
            :key="name"
            :value="name"
            :disabled="exists(id, name, '', editing)"
          >
            {{ modelName(name)
            }}{{ exists(id, name, "", editing) ? t("models.addedSuffix") : "" }}
          </option>
        </select>
        <p v-if="normalizedInput" class="endpoint">
          {{ model.trim() || "model-id" }} · {{ normalizedInput.endpoint }}
        </p>
        <p>{{ t("models.editorTestHint") }}</p>
        <p
          v-if="notice?.where === 'editor'"
          class="notice"
          :class="{ error: notice.error }"
          :role="notice.error ? 'alert' : 'status'"
        >
          {{ notice.text }}
        </p>
      </fieldset>
      <div class="buttons">
        <button
          class="secondary"
          type="button"
          :disabled="busy"
          @click="editor.close()"
        >
          {{ t("common.cancel") }}
        </button>
        <button class="primary" type="submit" :disabled="busy || !valid">
          {{ t("common.save") }}
        </button>
      </div>
    </form>
  </dialog>

  <dialog
    ref="confirmSwitch"
    tabindex="-1"
    :aria-label="t('models.switchConfirmTitle')"
    @cancel.prevent="cancelDefaultSwitch"
  >
    <template v-if="switchTarget">
      <h2>{{ t("models.switchConfirmTitle") }}</h2>
      <p>
        {{
          switchTarget.isLocal
            ? t("models.switchConfirmLocalDesc", {
                name: modelName(switchTarget.row.model),
                label: switchTarget.label,
              })
            : t("models.switchConfirmRemoteDesc", {
                name: modelName(switchTarget.row.model),
                label: switchTarget.label,
              })
        }}
      </p>
      <p class="endpoint switch-endpoint">{{ switchTarget.endpoint }}</p>
      <div class="buttons">
        <button class="secondary" type="button" @click="cancelDefaultSwitch">
          {{ t("common.cancel") }}
        </button>
        <button class="primary" type="button" @click="confirmDefaultSwitch">
          {{ t("models.confirmSwitch") }}
        </button>
      </div>
    </template>
  </dialog>

  <dialog
    ref="confirmDelete"
    tabindex="-1"
    :aria-label="t('models.deleteModel')"
    @cancel="busy && $event.preventDefault()"
  >
    <template v-if="current">
      <h2>
        {{
          t("models.deleteConfirmTitle", { name: modelName(current.model) })
        }}
      </h2>
      <p v-if="lastKey">
        {{
          t("models.deleteLastKeyDesc", {
            label: rowLabel(current, providerFor(current.id)),
          })
        }}
      </p>
      <p v-else>{{ t("models.deleteKeepKeyDesc") }}</p>
      <p v-if="removing === 0 && rows.length > 1">
        {{
          t("models.deleteNextDefault", { name: modelName(rows[1].model) })
        }}
      </p>
      <p v-if="notice?.where === 'delete'" class="notice error" role="alert">
        {{ notice.text }}
      </p>
      <div class="buttons">
        <button
          class="secondary"
          :disabled="busy"
          @click="confirmDelete.close()"
        >
          {{ t("common.cancel") }}
        </button>
        <button class="primary remove" :disabled="busy" @click="remove">
          {{ t("models.confirmDelete") }}
        </button>
      </div>
    </template>
  </dialog>
</template>

<style scoped>
.sections,
.tools,
.identity,
.key-row {
  display: flex;
  align-items: center;
}
.sections {
  gap: 4px;
  background: var(--seg-bg);
  padding: 4px;
  border-radius: 10px;
  align-self: flex-start;
  border: 1px solid var(--line-soft);
}
.sections button {
  color: var(--seg-ink);
  height: 32px;
  font-size: 13px;
  padding: 0 16px;
}
.sections button[aria-pressed="true"] {
  color: var(--seg-active-ink);
  font-weight: 600;
  background: var(--seg-active-bg);
  box-shadow: var(--seg-active-shadow);
}
.model-card {
  padding: 20px 22px;
}
.model-card h2 {
  font-size: 16px;
}
.model-card > .row:first-child {
  align-items: flex-start;
}
.add {
  height: 34px;
}
.model-row,
.default-row,
.empty {
  margin-top: 17px;
  padding-top: 16px;
  border-top: 1px solid var(--line);
}
.model-row + .model-row {
  margin-top: 12px;
  padding-top: 12px;
}
.identity {
  min-width: 0;
  column-gap: 11px;
  row-gap: 5px;
  flex-wrap: wrap;
}
.identity strong,
.empty strong {
  font-weight: 600;
}
.model-symbol {
  color: var(--model-symbol-ink);
  background: var(--model-symbol-bg);
  display: grid;
  place-items: center;
  width: 31px;
  height: 31px;
  border-radius: 9px;
}
.vendor {
  color: var(--muted);
  font-size: 13px;
}
.badge {
  color: var(--teal);
  font-size: 11px;
  background: var(--soft);
  border-radius: 5px;
  padding: 3px 7px;
}
.badge.local {
  color: var(--success);
  background: var(--success-bg);
}
.empty {
  display: flex;
  gap: 14px;
  align-items: center;
  padding-block: 22px 6px;
  color: var(--muted);
}
.empty > svg {
  color: var(--teal);
}
.empty p {
  margin-top: 3px;
}
.tools {
  gap: 4px;
}
.icon-action {
  width: 32px;
  height: 32px;
  color: var(--icon-btn);
  flex: none;
}
.icon-action:not(:disabled):hover {
  background: var(--soft);
  color: var(--teal);
}
.danger:not(:disabled):hover {
  background: var(--error-bg);
  color: var(--error-ink);
}
.test-note,
.editor p,
.endpoint {
  font-size: 12px;
}
.test-note {
  margin-top: 10px;
}
.notice {
  margin-top: 14px;
}
.default-row select {
  width: 56%;
}
details {
  margin-top: 17px;
  color: var(--muted);
  font-size: 13px;
}
summary {
  cursor: pointer;
  color: var(--link-ink);
  font-weight: 500;
}
summary:hover {
  color: var(--ink-strong);
}
details p {
  margin: 8px 0 0;
}
.endpoint {
  font-family: var(--font-mono);
  overflow-wrap: anywhere;
}
.switch-endpoint {
  margin-top: 10px;
  padding: 9px 12px;
  border-radius: 8px;
  background: var(--surface-soft);
  border: 1px solid var(--line);
  color: var(--ink);
}
.editor {
  width: min(580px, 92vw);
  max-height: 92vh;
  padding: 22px 26px;
}
.editor .link {
  margin: 0;
}
.field-label {
  margin: 18px 0 8px;
}
.field-label span {
  color: var(--muted);
  font-weight: 400;
}
.key-row {
  gap: 12px;
}
.fetch-btn {
  flex: none;
}
.fetched-pill {
  padding: 2px 8px;
  border-radius: 999px;
  background: var(--success-bg);
  color: var(--success);
  font-size: 11px;
  font-weight: 500;
  font-variant-numeric: tabular-nums;
}
.fetched-select {
  margin-top: 8px;
  font-family: var(--font-mono);
  font-size: 12.5px;
}
.secret {
  position: relative;
  flex: 1;
  min-width: 0;
}
.secret input {
  padding-right: 40px;
}
.secret .icon-action {
  position: absolute;
  right: 3px;
  top: 3px;
}
.editor .endpoint {
  margin-top: 7px;
}
.editor .buttons {
  margin-top: 26px;
}
.key-warning {
  color: var(--warn-ink);
}
.remove {
  background: var(--danger-bg);
  border-color: var(--danger-border);
  color: #ffffff;
}
.remove:not(:disabled):hover {
  background: var(--danger-hover);
}
</style>
