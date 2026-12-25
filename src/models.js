import { invoke } from "@tauri-apps/api/core";

const preference = "apkdev.analysis.v1";
const names = {
  "deepseek-chat": "DeepSeek Chat",
  "deepseek-reasoner": "DeepSeek Reasoner",
  "deepseek-flash": "DeepSeek Flash",
  "deepseek-v4-pro": "DeepSeek V4 Pro",
};

export function modelName(model) {
  return names[model] || model;
}

export function isLoopbackHost(host) {
  const lower = String(host || "").toLowerCase();
  return lower === "localhost" || lower === "127.0.0.1" || lower === "[::1]";
}

export function normalizeEndpoint(raw) {
  const trimmed = String(raw || "").trim();
  if (!trimmed || trimmed.length > 512) return null;
  if (/[\x00-\x20\x7f?#@\\]/.test(trimmed)) return null;
  let scheme = "";
  let rest = "";
  if (trimmed.startsWith("https://")) {
    scheme = "https";
    rest = trimmed.slice(8);
  } else if (trimmed.startsWith("http://")) {
    scheme = "http";
    rest = trimmed.slice(7);
  } else {
    return null;
  }
  const slash = rest.indexOf("/");
  const authority = slash >= 0 ? rest.slice(0, slash) : rest;
  const pathRaw = slash >= 0 ? rest.slice(slash) : "";
  if (!authority) return null;

  let host = "";
  let port = null;
  if (authority.startsWith("[")) {
    const end = authority.indexOf("]");
    if (end < 0) return null;
    host = authority.slice(0, end + 1);
    const after = authority.slice(end + 1);
    if (after) {
      if (!after.startsWith(":")) return null;
      const num = Number(after.slice(1));
      if (!Number.isInteger(num) || num <= 0 || num > 65535) return null;
      port = num;
    }
  } else {
    const colon = authority.lastIndexOf(":");
    if (colon >= 0) {
      host = authority.slice(0, colon);
      const num = Number(authority.slice(colon + 1));
      if (!Number.isInteger(num) || num <= 0 || num > 65535) return null;
      port = num;
    } else {
      host = authority;
    }
  }

  if (!host || !/^[a-zA-Z0-9.\-:\[\]]+$/.test(host)) return null;
  const isLocal = isLoopbackHost(host);
  if (scheme === "http" && !isLocal) return null;

  const hostLower = host.toLowerCase();
  const defaultPort = scheme === "https" ? 443 : 80;
  const origin =
    port && port !== defaultPort
      ? `${scheme}://${hostLower}:${port}`
      : `${scheme}://${hostLower}`;

  const cleanPath = pathRaw.replace(/\/+$/, "");
  const fullPath = !cleanPath
    ? "/v1/chat/completions"
    : cleanPath.endsWith("/chat/completions")
      ? cleanPath
      : `${cleanPath}/chat/completions`;

  return {
    endpoint: `${origin}${fullPath}`,
    origin,
    isLocal,
    hostLabel: origin.replace(/^https?:\/\//, ""),
  };
}

export function validModelId(model) {
  const m = String(model || "").trim();
  return m.length > 0 && m.length <= 128 && /^[\x21-\x7e]+$/.test(m) && !/["'\\]/.test(m);
}

export function rowEndpoint(row, provider) {
  if (!provider?.customEndpoint) return provider?.endpoint || "";
  const parsed = normalizeEndpoint(row?.endpoint || provider.endpoint);
  return parsed ? parsed.endpoint : "";
}

export function endpointAccount(row, provider) {
  if (!provider?.customEndpoint) return row.id;
  const parsed = normalizeEndpoint(row?.endpoint || provider.endpoint);
  return parsed ? `endpoint:${parsed.origin}` : row.id;
}

export function isLocalRow(row, provider) {
  if (!provider?.customEndpoint) return false;
  return Boolean(normalizeEndpoint(row?.endpoint || provider.endpoint)?.isLocal);
}

export function rowKey(row) {
  return `${row.id}::${row.endpoint || ""}::${row.model}`;
}

export function rowLabel(row, provider) {
  if (!provider) return row.id;
  if (!provider.customEndpoint) return provider.label;
  const parsed = normalizeEndpoint(row.endpoint || provider.endpoint);
  if (provider.id === "ollama") return "Ollama (Local)";
  if (provider.id === "lmstudio") return "LM Studio (Local)";
  if (parsed?.isLocal) return `Local (${parsed.hostLabel})`;
  return parsed?.hostLabel || provider.label;
}

function serializeRow(row) {
  const out = { id: row.id, model: row.model };
  if (row.endpoint) out.endpoint = row.endpoint;
  return out;
}

// The first row is the default. Older installations only stored { id, model }.
// Keep the same minimal fields so changing the default never touches credentials.
export function savedModels(providers, storage = localStorage) {
  const raw = storage.getItem(preference);
  let saved;
  try {
    saved = JSON.parse(raw);
  } catch {
    return [];
  }
  if (!saved) return [];
  const rows = [];
  for (const entry of [
    saved,
    ...(Array.isArray(saved.others) ? saved.others : []),
  ]) {
    const provider = providers.find((p) => p.id === entry?.id);
    if (!provider) continue;
    const model = typeof entry.model === "string" ? entry.model.trim() : "";
    if (provider.allowCustomModel) {
      if (!validModelId(model)) continue;
    } else if (!provider.models.includes(model)) {
      continue;
    }
    let endpoint = "";
    if (provider.customEndpoint) {
      const parsed = normalizeEndpoint(entry.endpoint || provider.endpoint);
      if (!parsed) continue;
      endpoint = parsed.endpoint;
    }
    const candidate = endpoint
      ? { id: provider.id, model, endpoint }
      : { id: provider.id, model };
    if (!rows.some((row) => rowKey(row) === rowKey(candidate))) {
      rows.push(candidate);
    }
  }
  return rows;
}

export function saveChoice(id, model, others = [], endpoint = "") {
  const choice = endpoint ? { id, model, endpoint } : { id, model };
  if (others.length) choice.others = others.map(serializeRow);
  localStorage.setItem(preference, JSON.stringify(choice));
}

export function saveModels(rows) {
  if (!rows.length) localStorage.removeItem(preference);
  else saveChoice(rows[0].id, rows[0].model, rows.slice(1), rows[0].endpoint || "");
}

export function configuredModels(providers, saved, keyAccounts) {
  const rows = saved.filter((row) => {
    const provider = providers.find((p) => p.id === row.id);
    if (!provider) return false;
    if (isLocalRow(row, provider)) return true;
    return keyAccounts.includes(endpointAccount(row, provider));
  });
  // A key may outlive WebView preferences, or have been saved by an older build.
  for (const provider of providers) {
    if (
      !provider.customEndpoint &&
      keyAccounts.includes(provider.id) &&
      !rows.some((r) => r.id === provider.id)
    ) {
      rows.push({ id: provider.id, model: provider.models[0] });
    }
  }
  return rows;
}

export function resolveModelRow(row, providers) {
  const base = providers.find((p) => p.id === row?.id);
  if (!base || !row) return null;
  const endpoint = rowEndpoint(row, base);
  const isLocal = isLocalRow(row, base);
  const label = rowLabel(row, base);
  return {
    key: rowKey(row),
    id: row.id,
    model: row.model,
    endpoint,
    isLocal,
    label,
    provider: {
      ...base,
      label,
      endpoint,
      isLocal,
    },
  };
}

export function estimateTokens(text) {
  const str = String(text || "");
  if (!str) return 0;
  let ascii = 0;
  let nonAscii = 0;
  for (let i = 0; i < str.length; i++) {
    if (str.charCodeAt(i) < 128) ascii++;
    else nonAscii++;
  }
  return nonAscii + Math.ceil(ascii / 4);
}

export async function listConfiguredModels() {
  const providers = await invoke("model_providers");
  const saved = savedModels(providers);
  const accountsToCheck = new Map();
  for (const row of saved) {
    const base = providers.find((p) => p.id === row.id);
    if (!base || isLocalRow(row, base)) continue;
    const acct = endpointAccount(row, base);
    if (!accountsToCheck.has(acct)) {
      accountsToCheck.set(acct, {
        id: base.id,
        endpoint: base.customEndpoint ? rowEndpoint(row, base) : null,
      });
    }
  }
  if (!saved.length) {
    for (const base of providers) {
      if (!base.customEndpoint && !accountsToCheck.has(base.id)) {
        accountsToCheck.set(base.id, { id: base.id, endpoint: null });
      }
    }
  }
  const keyAccounts = [];
  await Promise.all(
    [...accountsToCheck.entries()].map(async ([acct, req]) => {
      try {
        if (await invoke("has_api_key", req)) keyAccounts.push(acct);
      } catch {
        /* Ignore unreadable credential store entries. */
      }
    }),
  );
  const rows = configuredModels(providers, saved, keyAccounts)
    .map((row) => resolveModelRow(row, providers))
    .filter(Boolean);
  return { providers, rows };
}

export async function modelChoice() {
  const providers = await invoke("model_providers");
  const [selected] = savedModels(providers);
  const resolved = resolveModelRow(selected, providers);
  if (!resolved) {
    return { providers, provider: null, model: "" };
  }
  return {
    providers,
    provider: resolved.provider,
    model: resolved.model,
  };
}

export function timestamp(now = new Date()) {
  const pair = (n) => String(n).padStart(2, "0");
  return (
    String(now.getFullYear()) +
    pair(now.getMonth() + 1) +
    pair(now.getDate()) +
    "_" +
    pair(now.getHours()) +
    pair(now.getMinutes()) +
    pair(now.getSeconds())
  );
}

export function selectedDevice(devices, previous) {
  const online = devices.filter((d) => d.status === "device");
  if (online.some((d) => d.serial === previous)) return previous;
  return online.length === 1 ? online[0].serial : "";
}
