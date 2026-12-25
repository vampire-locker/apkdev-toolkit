<script setup>
defineProps({ project: Boolean, merge: Boolean, compact: Boolean })
</script>
<template>
  <span class="emblem" :class="{ compact }" aria-hidden="true">
    <svg v-if="merge" viewBox="0 0 40 40" width="28" height="28" fill="none">
      <rect x="6" y="7" width="16" height="20" rx="4" stroke="currentColor" stroke-width="1.6" opacity=".48" />
      <rect x="16" y="13" width="18" height="20" rx="4" fill="var(--emblem-card)" stroke="currentColor" stroke-width="1.6" />
      <path d="M21 26.5 25 18l4 8.5m-6.4-2.4h4.8" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" />
    </svg>
    <svg v-else-if="project" viewBox="0 0 40 40" width="28" height="28" fill="none">
      <path d="M6 12.5A3.5 3.5 0 0 1 9.5 9h6.2a2.5 2.5 0 0 1 1.9.9l1.8 2.1h11.1A3.5 3.5 0 0 1 34 15.5v13A3.5 3.5 0 0 1 30.5 32h-21A3.5 3.5 0 0 1 6 28.5v-16Z" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round" />
      <path d="M16.5 19.5c-1.1 0-1.5.5-1.5 1.3v.9c0 .7-.4 1.1-1 1.3.6.2 1 .6 1 1.3v.9c0 .8.4 1.3 1.5 1.3m7-7c1.1 0 1.5.5 1.5 1.3v.9c0 .7.4 1.1 1 1.3-.6.2-1 .6-1 1.3v.9c0 .8-.4 1.3-1.5 1.3" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" opacity=".78" />
    </svg>
    <svg v-else viewBox="0 0 40 40" width="28" height="28" fill="none">
      <path d="M20 6 32 12.6v14.8L20 34 8 27.4V12.6L20 6Z" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round" />
      <path d="M8.6 13 20 19.4 31.4 13M20 19.4v14" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" opacity=".55" />
      <path d="M14.5 9.5 26 15.8v5.2" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" />
    </svg>
  </span>
</template>

<style scoped>
.emblem {
  width: 56px;
  height: 56px;
  border-radius: 15px;
  display: grid;
  place-items: center;
  flex: none;
  color: var(--ink);
  background: var(--emblem-bg);
  border: 1px solid var(--emblem-border);
  box-shadow: var(--emblem-shadow);
  transition: transform .18s ease, border-color .18s ease, box-shadow .18s ease;
}
.emblem.compact {
  width: 42px;
  height: 42px;
  border-radius: 11px;
}
.emblem.compact svg {
  width: 22px;
  height: 22px;
}
</style>
