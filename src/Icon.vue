<script setup>
defineProps({ name: String, size: { type: Number, default: 18 } })
const paths = {
  plus: 'M5 12h14M12 5v14',
  edit: 'M14 5l5 5M4 20l4.5-1L21 6.5a1.4 1.4 0 0 0 0-2L19.5 3a1.4 1.4 0 0 0-2 0L5 15.5zM13 20h8',
  link: 'M10 13a4.5 4.5 0 0 0 6.7.4l3.1-3.1a4.4 4.4 0 0 0-6.2-6.2L11.8 6M14 11a4.5 4.5 0 0 0-6.7-.4l-3.1 3.1a4.4 4.4 0 0 0 6.2 6.2l1.8-1.9',
  eye: 'M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12Zm13 0a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z',
  hidden: 'M3 3l18 18M9.5 5.4A10 10 0 0 1 12 5c6.5 0 10 7 10 7s-1 2.1-3.2 4.1M6 7.2A18 18 0 0 0 2 12s3.5 7 10 7c1.7 0 3.2-.4 4.4-1M10 10a3 3 0 0 0 4 4',
  signal: 'M3 13h4l3-9 4 16 3-9 2 2h2',
  device: 'M8 2h8a2 2 0 0 1 2 2v16a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2zm3 17h2M3 12h5l2-4 3 7 2-3h6',
  stop: 'M5 5h14v14H5z',
  spark: 'M10 4c0 6 3 9 8 9-5 0-8 3-8 8 0-5-3-8-8-8 5 0 8-3 8-9Zm9-2v6m-3-3h6',
  palette: 'M12 2.5a9.5 9.5 0 0 0 0 19h1.6a2.4 2.4 0 0 0 0-4.8h-.8a1.9 1.9 0 0 1 0-3.8h3.4a5.3 5.3 0 0 0 0-10.4H12ZM7.6 11.4a.7.7 0 1 0 0-.01M9.8 7.3a.7.7 0 1 0 0-.01M14.5 7.3a.7.7 0 1 0 0-.01',
  globe: 'M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20ZM2.5 12h19M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10Z',
  settings: 'M3 6h9m4 0h5M3 12h3m4 0h11M3 18h11m4 0h3M16 6a2 2 0 1 1-4 0 2 2 0 0 1 4 0ZM10 12a2 2 0 1 1-4 0 2 2 0 0 1 4 0ZM18 18a2 2 0 1 1-4 0 2 2 0 0 1 4 0Z',
  merge: 'M5 4v4c0 3 7 3 7 7v6m7-17v4c0 3-7 3-7 7m-4 2 4 4 4-4M3 4h4m10 0h4',
  layers: 'm12 3 10 5-10 5L2 8zM2 12l10 5 10-5M2 16l10 5 10-5',
  rocket: 'M9 15c2-7 6-12 12-12 0 6-5 10-12 12Zm0 0-3-3-3 1 3-5 6-.3M9 15l3 3-1 3 5-3 .3-6M4 17l-1 4 4-1m8-12h.1',
  inspect: 'M13 18H5V3h10l4 4v4m-5-8v5h5M8 10h4m-4 4h2m10 2a3.5 3.5 0 1 1-7 0 3.5 3.5 0 1 1 7 0ZM19 19l3 3',
  search: 'M11 19a8 8 0 1 0 0-16 8 8 0 0 0 0 16Zm10 2-4.35-4.35',
  archive: 'M3 7a2 2 0 0 1 2-2h4.5l2 2H19a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7Zm4 6h4m-4 3.5h8',
  diff: 'M4 5a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V5Zm10 0a2 2 0 0 1 2-2h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2h-2a2 2 0 0 1-2-2V5ZM6.5 9h3M8 7.5v3M15.5 14h3',
  file: 'M14 3H6a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V9l-6-6Zm0 0v6h6',
  swap: 'M7 7h12m0 0-3-3m3 3-3 3M17 17H5m0 0 3-3m-3 3 3 3',
  chevronRight: 'm9 6 6 6-6 6',
  decode: 'M3 8h18v12H3zM2 4h20v4H2zm7 8h6m-3 0v5m-2-2 2 2 2-2',
  build: 'm12 2 9 5v10l-9 5-9-5V7zm0 20V12L3 7m9 5 9-5M7.5 4.5l9 5',
  align: 'M12 2v4m0 12v4M3 7h18v4H3zm4 7h10v4H7z',
  pen: 'm4 15-1 6 6-1L21 8l-5-5L4 15zm9-9 5 5M4 15l5 5m4 1h8',
  verify: 'm12 3 8 3v5c0 5-3 8-8 10-5-2-8-5-8-10V6zm-4 9 3 3 5-6',
  tools: 'M3 4h18v13H3zM8 21h8m-4-4v4M7 9l2 2-2 2m5 0h4',
  folder: 'M3 18V6a2 2 0 0 1 2-2h5l3 3h6q2 0 2 2v9q0 2-2 2H5q-2 0-2-2ZM4 10h16',
  info: 'M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0Zm-10 5v-5h-1m1-5v.6',
  play: 'M6 4 20 12 6 20z',
  expand: 'M8 3H3v5m13-5h5v5M3 16v5h5m13-5v5h-5',
  shrink: 'M3 8h5V3m13 5h-5V3M8 21v-5H3m13 5v-5h5',
  terminal: 'm4 6 6 6-6 6m9 0h7',
  copy: 'M9 9h12v12H9zM5 15H3V3h12v2',
  trash: 'M4 6h16M6 6l1 15h10l1-15m-9 0V3h6v3m-5 4v7m4-7v7',
  check: 'm4 12 5 5L20 6',
  close: 'M6 6l12 12M18 6 6 18',
  refresh: 'M3 11a9 9 0 0 1 15-6l2 3m0-5v5h-5M21 13a9 9 0 0 1-15 6l-2-3m0 5v-5h5',
  external: 'M14 4h6v6m0-6-9 9M9 5H4v15h15v-5',
  down: 'M12 3v12m-5-5 5 5 5-5M4 17v4h16v-4',
  arrow: 'M4 12h16m-6-6 6 6-6 6',
  chevronUp: 'm6 15 6-6 6 6',
  chevronDown: 'm6 9 6 6 6-6',
  sidebar: 'M4 5a2 2 0 0 1 2-2h12a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V5Zm5-2v18',
  help: 'M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0Zm-13-3a3 3 0 1 1 4.7 2.5q-1.7 1-1.7 2.5m0 3v.1',
}
</script>

<template>
  <svg :width="size" :height="size" viewBox="0 0 24 24" :fill="name === 'play' ? 'currentColor' : 'none'" stroke="currentColor" stroke-width="1.55" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <path :d="paths[name]" />
  </svg>
</template>
