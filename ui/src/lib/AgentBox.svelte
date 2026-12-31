<script lang="ts">
  // FR-119: who runs in a row, as one mark: the agent's glyph (or an icon) in a box, its status as a dot on the corner.
  import Icon, { type IconName } from "./Icon.svelte";
  import { GLYPH } from "./sidebar";

  let { agent = "", icon = "terminal", dot = "", big = false, off = false }: {
    agent?: string;
    icon?: IconName; // shown when there is no agent
    dot?: string; // blocked | approve | working | done | stuck | idle; "" = no dot
    big?: boolean;
    off?: boolean; // its host can't be reached
  } = $props();
</script>

<span class="abox" class:big class:off aria-hidden="true">
  <span class="mark {agent}">{#if GLYPH[agent]}{GLYPH[agent]}{:else}<Icon name={icon} size={big ? 13 : 10} />{/if}</span>
  {#if dot && !off}<i class="dot {dot}"></i>{/if}
</span>

<style>
  .abox {
    position: relative;
    display: block;
    flex: none;
    width: 18px;
    height: 18px;
  }
  .abox.big {
    width: 24px;
    height: 24px;
  }
  .mark {
    display: grid;
    place-items: center;
    width: 100%;
    height: 100%;
    border-radius: 5px;
    background: var(--field);
    color: var(--muted);
    font: 10px/1 system-ui, -apple-system, sans-serif;
  }
  .big .mark {
    font-size: 13px;
  }
  .mark.claude { color: var(--tx-claude); }
  .mark.omp { color: var(--tx-purple); }
  .mark.codex { color: var(--tx-codex); }
  .mark.opencode { color: var(--tx-blue); }
  .mark.commandcode { color: var(--tx-commandcode); }
  .mark.gemini { color: var(--tx-gemini); }
  .mark.agy { color: var(--tx-agy); }
  .off .mark {
    color: var(--muted);
  }
  .dot {
    position: absolute;
    right: -3px;
    bottom: -3px;
    box-sizing: border-box;
    width: 9px;
    height: 9px;
    border: 1.5px solid var(--row, var(--side)); /* the row's own background, so the dot reads as cut out of the box */
    border-radius: 50%;
    background: var(--dot-idle);
  }
  .dot.blocked { background: var(--dot-amber); }
  .dot.approve { background: var(--tx-purple); }
  .dot.stuck { background: var(--tx-red); }
  .dot.done { background: var(--tx-green); }
  .dot.working {
    background: var(--tx-blue);
    animation: pulse 1.4s ease-in-out infinite; /* FR-52: working = pulsing */
  }
  @keyframes pulse {
    50% {
      opacity: 0.3;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .dot.working {
      animation: none;
    }
  }
</style>
