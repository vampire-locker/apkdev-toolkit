<script setup>
import { computed, h } from "vue";
import { blocks, inline } from "./markdown";
import { useT } from "./i18n";
import Icon from "./Icon.vue";
const props = defineProps({ text: String });
defineEmits(["copy"]);
const { t } = useT();
const parts = computed(() => blocks(props.text));
const InlineText = ({ value }) =>
  inline(value).map((piece) => h(piece.tag, piece.text));
</script>
<template>
  <div class="markdown">
    <template v-for="(part, i) in parts" :key="i">
      <section v-if="part.tag === 'pre'" class="codebox">
        <div class="row">
          {{ part.lang || t("chat.codeBlockLabel")
          }}<button class="link" @click="$emit('copy', part.text)">
            <Icon name="copy" :size="13" />{{ t("chat.copyCode") }}
          </button>
        </div>
        <pre><code>{{ part.text }}</code></pre>
      </section>
      <div v-else-if="part.rows" class="tablebox">
        <table>
          <tbody>
            <tr v-for="(row, j) in part.rows" :key="j">
              <component :is="j ? 'td' : 'th'" v-for="(cell, k) in row" :key="k"
                ><InlineText :value="cell"
              /></component>
            </tr>
          </tbody>
        </table>
      </div>
      <component v-else-if="part.items" :is="part.tag">
        <li v-for="(item, j) in part.items" :key="j">
          <InlineText :value="item" />
        </li>
      </component>
      <hr v-else-if="part.tag === 'hr'" />
      <component v-else :is="part.tag"
        ><InlineText :value="part.text"
      /></component>
    </template>
  </div>
</template>
<style scoped>
.markdown {
  line-height: 1.75;
  overflow-wrap: anywhere;
  user-select: text;
}
.markdown p {
  font: inherit;
  color: inherit;
  margin: 4px 0;
}
.markdown :is(h3, h4, h5, h6) {
  color: var(--ink-strong);
  font-size: 15px;
  font-weight: 600;
  margin: 14px 0 4px;
}
.markdown h3 {
  font-size: 16px;
}
.markdown > :first-child {
  margin-top: 0;
}
ul,
ol {
  padding-left: 24px;
  margin: 6px 0;
}
blockquote {
  margin: 8px 0;
  border-left: 3px solid var(--quote-border);
  padding: 4px 12px;
  color: var(--quote-ink);
}
hr {
  border: 0;
  border-top: 1px solid var(--line);
}
.codebox {
  background: var(--surface-subtle);
  border: 1px solid var(--line);
  border-radius: 9px;
  margin: 10px 0;
}
.codebox .row {
  border-bottom: 1px solid var(--line);
  color: var(--muted);
  padding: 2px 12px;
  font-size: 12px;
}
pre {
  position: static;
  white-space: pre;
  overflow: auto;
  padding: 12px;
}
.markdown :deep(code) {
  font-family: var(--font-mono);
  font-size: 12px;
  line-height: 1.7;
  background: var(--inline-code-bg);
  border-radius: 4px;
  padding: 2px 4px;
}
pre code {
  padding: 0;
  background: transparent;
}
.tablebox {
  overflow-x: auto;
  margin: 10px 0;
}
table {
  border-collapse: collapse;
  font-size: 13px;
  width: 100%;
}
th,
td {
  border: 1px solid var(--line);
  padding: 5px 10px;
  min-width: 68px;
  text-align: left;
}
th {
  background: var(--soft);
}
</style>
