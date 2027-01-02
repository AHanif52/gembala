<script lang="ts">
  const P: Record<string, string> = {
    back: "M19 12H5m7-7-7 7 7 7",
    agent: "M12 8V4H8M4 8h16v12H4zM2 14h2m16 0h2M15 13v2m-6-2v2",
    machine: "M3 4h18v12H3zM8 20h8m-4-4v4",
    set: "M4 7h10m4 0h2M4 17h2m4 0h10M16 5v4M8 15v4",
    up: "M12 19V5m-7 7 7-7 7 7",
    stop: "M6 6h12v12H6z",
    plus: "M12 5v14M5 12h14",
    go: "m9 6 6 6-6 6",
    down: "m6 9 6 6 6-6",
    lock: "M5 11h14v10H5zM8 11V7a4 4 0 0 1 8 0v4",
    turn: "M20 9V5m0 4h-4m4 0a8 8 0 1 0 0 7M9 10h6v6H9z",
    x: "M6 6l12 12M18 6 6 18",
    ok: "M5 12l5 5L20 7",
    term: "m5 7 5 5-5 5m7 0h7",
    scan: "M4 8V5a1 1 0 0 1 1-1h3m8 0h3a1 1 0 0 1 1 1v3m0 8v3a1 1 0 0 1-1 1h-3m-8 0H5a1 1 0 0 1-1-1v-3M8 12h8",
  };
  let { n }: { n: string } = $props();
</script>

<svg viewBox="0 0 24 24" aria-hidden="true"><path d={P[n]} /></svg>

<style>
  svg {
    flex: none;
    width: 20px;
    height: 20px;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
