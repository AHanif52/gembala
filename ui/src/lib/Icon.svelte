<script module lang="ts">
  // FR-119: the line icons of the rework screens (Lucide, ISC license), drawn as strokes so they take the text color.
  const box = (x: number, y: number, w: number, h: number, r = 2) =>
    `M${x + r} ${y}h${w - 2 * r}a${r} ${r} 0 0 1 ${r} ${r}v${h - 2 * r}a${r} ${r} 0 0 1-${r} ${r}h-${w - 2 * r}a${r} ${r} 0 0 1-${r}-${r}v-${h - 2 * r}a${r} ${r} 0 0 1 ${r}-${r}z`;
  const ring = (x: number, y: number, r: number) => `M${x - r} ${y}a${r} ${r} 0 1 0 ${2 * r} 0a${r} ${r} 0 1 0-${2 * r} 0`;
  const PATH = {
    laptop: `${box(3, 4, 18, 12)}M2 20h20`,
    server: `${box(2, 2, 20, 8)}${box(2, 14, 20, 8)}M6 6h.01M6 18h.01`,
    plus: "M5 12h14M12 5v14",
    search: `${ring(11, 11, 8)}M21 21l-4.3-4.3`,
    hand: "M18 11V6a2 2 0 0 0-4 0M14 10V4a2 2 0 0 0-4 0v2M10 10.5V6a2 2 0 0 0-4 0v8M18 8a2 2 0 1 1 4 0v6a8 8 0 0 1-8 8h-2c-2.8 0-4.5-.86-5.99-2.34l-3.6-3.6a2 2 0 0 1 2.83-2.82L7 15",
    check: "M20 6 9 17l-5-5",
    message: "M7.9 20A9 9 0 1 0 4 16.1L2 22Z",
    timer: `M10 2h4M12 14l3-3${ring(12, 14, 8)}`,
    terminal: "M4 17l6-6-6-6M12 19h8",
    columns: `${box(3, 3, 18, 18)}M12 3v18`,
    grid: `${box(3, 3, 18, 18)}M3 12h18M12 3v18`,
    workflow: `${box(3, 3, 8, 8)}M7 11v4a2 2 0 0 0 2 2h4${box(13, 13, 8, 8)}`,
    down: "M6 9l6 6 6-6",
    right: "M9 18l6-6-6-6",
    up: "M5 12l7-7 7 7M12 19V5",
    cut: "M12 20h.01M8.5 16.429a5 5 0 0 1 7 0M5 12.859a10 10 0 0 1 5.17-2.69M19 12.859a10 10 0 0 0-2.007-1.523M2 8.82a15 15 0 0 1 4.177-2.643M22 8.82a15 15 0 0 0-11.288-3.764M2 2l20 20",
    sun: `${ring(12, 12, 4)}M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41`,
    moon: "M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z",
    bell: "M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9M10.3 21a1.94 1.94 0 0 0 3.4 0",
    bellOff: "M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9M10.3 21a1.94 1.94 0 0 0 3.4 0M3 3l18 18",
    pin: "M9 3h6M10 3v6l-3 4h10l-3-4V3M12 13v8",
    phone: `${box(5, 2, 14, 20)}M12 18h.01`,
    gear: `M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z${ring(12, 12, 3)}`,
    send: "M22 2l-7 20-4-9-9-4ZM22 2 11 13",
    plan: "M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7ZM14 2v4a2 2 0 0 0 2 2h4M9 15l2 2 4-4",
    bot: `M12 8V4H8${box(4, 8, 16, 12)}M2 14h2M20 14h2M15 13v2M9 13v2`,
    cpu: `${box(4, 4, 16, 16)}${box(9, 9, 6, 6, 1)}M15 2v2M15 20v2M2 15h2M2 9h2M20 15h2M20 9h2M9 2v2M9 20v2`,
    sliders: "M21 4h-7M10 4H3M21 12h-9M8 12H3M21 20h-5M12 20H3M14 2v4M8 10v4M16 18v4",
    palette: "M12 22a10 10 0 1 1 10-10c0 2.8-2.2 4-4 4h-2.5a2 2 0 0 0-1.5 3.3A1.7 1.7 0 0 1 12 22ZM13.5 6.5h.01M17.5 10.5h.01M8.5 7.5h.01M6.5 12.5h.01",
    keyboard: `${box(2, 4, 20, 16)}M6 8h.01M10 8h.01M14 8h.01M18 8h.01M6 12h.01M10 12h.01M14 12h.01M18 12h.01M7 16h10`,
    bar: `${box(3, 3, 18, 18)}M3 15h18`,
    shield: "M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1Z",
    tag: `M12.59 2.59A2 2 0 0 0 11.17 2H4a2 2 0 0 0-2 2v7.17a2 2 0 0 0 .59 1.42l8.7 8.7a2.43 2.43 0 0 0 3.42 0l6.58-6.58a2.43 2.43 0 0 0 0-3.42ZM7.5 7.5h.01`,
    pulse: "M22 12h-4l-3 9L9 3l-3 9H2",
    left: "M19 12H5M12 19l-7-7 7-7",
    x: "M18 6 6 18M6 6l12 12",
    folder: "M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z",
    file: "M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7ZM14 2v4a2 2 0 0 0 2 2h4",
    lock: `${box(3, 11, 18, 11)}M7 11V7a5 5 0 0 1 10 0v4`,
    refresh: "M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8M21 3v5h-5",
    globe: `${ring(12, 12, 10)}M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20M2 12h20`,
    copy: `${box(8, 8, 14, 14)}M4 16a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2`,
    branch: `M6 3v12M18 9a9 9 0 0 1-9 9${ring(18, 6, 3)}${ring(6, 18, 3)}`,
    checks: "M13 5h8M13 12h8M13 19h8M3 17l2 2 4-4M3 7l2 2 4-4",
    commit: `M3 12h6M15 12h6${ring(12, 12, 3)}`,
    files: "M20 7h-3a2 2 0 0 1-2-2V2M9 18a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h7l4 4v10a2 2 0 0 1-2 2ZM3 7.6v12.8A1.6 1.6 0 0 0 4.6 22h9.8",
    stop: `${ring(12, 12, 10)}${box(9, 9, 6, 6, 1)}`,
    dots: `${ring(5, 12, 1)}${ring(12, 12, 1)}${ring(19, 12, 1)}`,
  };
  export type IconName = keyof typeof PATH;
</script>

<script lang="ts">
  let { name, size = 12 }: { name: IconName; size?: number } = $props();
</script>

<svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d={PATH[name]} /></svg>

<style>
  svg {
    display: block;
    flex: none;
  }
</style>
