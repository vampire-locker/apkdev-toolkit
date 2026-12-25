<script setup>
import { computed } from "vue";
import Icon from "./Icon.vue";
import { verificationAdvice } from "./alignment";
import { useT } from "./i18n";

const props = defineProps({ report: { type: Object, required: true } });
defineEmits(["next", "environment"]);
const { t, locale } = useT();

function zipMessage(item) {
  if (item.status === "passed") return t("verification.zipPassed");
  if (item.status === "misaligned") {
    return t("verification.zipMisaligned", { count: item.details.length });
  }
  if (item.status === "error") return t("verification.zipError");
  return item.message;
}

function elfMessage(item, summary) {
  if (!summary) return item.message;
  if (item.status === "misaligned") {
    return summary.errors > 0
      ? t("verification.elfMisalignedAndError", {
          bad: summary.misaligned64,
          errors: summary.errors,
        })
      : t("verification.elfMisaligned", {
          bad: summary.misaligned64,
          total: summary.libs64,
        });
  }
  if (item.status === "error") {
    return summary.errors > 0
      ? t("verification.elfErrorCount", { errors: summary.errors })
      : t("verification.elfError");
  }
  if (item.status === "passed") {
    if (summary.libs64 === 0 && summary.libs32 === 0) {
      return t("verification.elfNone");
    }
    if (summary.libs64 === 0) {
      return t("verification.elfOnly32", { count: summary.libs32 });
    }
    return t("verification.elfPassed", { count: summary.libs64 });
  }
  return item.message;
}

function signatureMessage(item) {
  if (item.status === "passed") {
    const schemes = [];
    for (const line of item.details || []) {
      const m = line.match(/^Verified using (v[\d.]+)\b.*:\s*true$/i);
      if (m) schemes.push(m[1]);
    }
    if (schemes.length) {
      const sep = locale.value === "en" ? ", " : "、";
      return t("verification.sigPassedSchemes", {
        schemes: schemes.join(sep),
      });
    }
    return t("verification.sigPassed");
  }
  if (item.status === "unsigned") return t("verification.sigUnsigned");
  if (item.status === "invalid") return t("verification.sigInvalid");
  if (item.status === "error") return t("verification.sigError");
  return item.message;
}

const checks = computed(() => {
  const rows = [
    {
      kind: "zip",
      label: t("verification.zipAlignment"),
      ...props.report.alignment,
      message: zipMessage(props.report.alignment),
    },
  ];
  if (props.report.nativeElf) {
    rows.push({
      kind: "elf",
      label: t("verification.nativeElf"),
      ...props.report.nativeElf,
      message: elfMessage(props.report.nativeElf, props.report.elfSummary),
    });
  }
  rows.push({
    kind: "sig",
    label: t("verification.apkSignature"),
    ...props.report.signature,
    message: signatureMessage(props.report.signature),
  });
  return rows;
});
const needsTools = computed(() =>
  checks.value.some((item) => item.status === "unavailable"),
);
const guidance = computed(() => verificationAdvice(props.report, locale.value));
</script>

<template>
  <section class="panel report" :aria-label="t('verification.title')">
    <div class="row report-head">
      <h2>{{ t("verification.title") }}</h2>
      <button
        v-if="needsTools"
        type="button"
        class="link"
        @click="$emit('environment')"
      >
        {{ t("verification.checkEnv") }} <Icon name="arrow" :size="14" />
      </button>
    </div>
    <div v-for="item in checks" :key="item.kind" class="check-row">
      <div class="check-main">
        <strong>{{ item.label }}</strong>
        <span class="badge" :class="item.status">
          <Icon
            :name="item.status === 'passed' ? 'check' : 'info'"
            :size="14"
          />{{ t("verification.status." + item.status) }}
        </span>
        <p>{{ item.message }}</p>
      </div>
      <details v-if="item.details.length">
        <summary>
          {{
            item.status === "misaligned"
              ? item.kind === "elf"
                ? t("verification.detailsElfMisaligned")
                : t("verification.detailsMisaligned")
              : item.status === "passed"
                ? t("verification.detailsPassed")
                : t("verification.detailsOther")
          }}
        </summary>
        <pre tabindex="0">{{ item.details.join("\n") }}</pre>
      </details>
    </div>
    <div v-if="guidance" class="row guidance">
      <p>{{ guidance.text }}</p>
      <button
        v-if="guidance.primary"
        type="button"
        class="primary"
        @click="$emit('next', guidance.primary)"
      >
        {{ guidance.label }} <Icon name="arrow" :size="15" />
      </button>
    </div>
  </section>
</template>

<style scoped>
.report {
  overflow: hidden;
}
.report-head {
  min-height: 44px;
  padding: 0 20px;
}
.check-row {
  padding: 12px 20px;
  border-top: 1px solid var(--line-soft);
}
.check-main {
  display: grid;
  grid-template-columns: 124px 112px 1fr;
  align-items: center;
  gap: 8px;
}
.check-main strong {
  font-size: 13px;
  font-weight: 600;
}
.check-main p {
  overflow-wrap: anywhere;
}
.badge {
  justify-self: start;
  display: inline-flex;
  gap: 4px;
  align-items: center;
  font-size: 12px;
  font-weight: 500;
  color: var(--warn-ink);
}
.badge.passed {
  color: var(--success);
}
.badge.invalid,
.badge.error {
  color: var(--error-ink);
}
details {
  margin-top: 5px;
}
summary {
  width: fit-content;
  margin-left: 244px;
  font-size: 12px;
  cursor: pointer;
  color: var(--link-ink);
  font-weight: 500;
}
summary:hover {
  color: var(--ink-strong);
}
details pre {
  position: static;
  margin-top: 9px;
  padding: 10px 12px;
  border-radius: 7px;
  background: var(--surface-subtle);
  font-family: var(--font-mono);
  font-variant-numeric: tabular-nums;
  max-height: 210px;
  overflow: auto;
  user-select: text;
}
.guidance {
  background: var(--soft);
  padding: 11px 20px;
}
.guidance p {
  flex: 1;
  color: var(--guidance-ink);
}
.guidance button {
  height: 33px;
  padding: 0 14px;
  font-size: 13px;
}
@media (max-width: 940px) {
  .guidance {
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 8px;
  }
  .guidance p {
    flex-basis: 100%;
  }
}
</style>
