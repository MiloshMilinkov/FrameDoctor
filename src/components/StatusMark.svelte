<script lang="ts">
  import type { Status } from "../lib/types";

  let { status }: { status: Status } = $props();
  const glyph: Record<Status, string> = { Ok: "✓", Warn: "!", Info: "i", Manual: "?", Error: "×" };
  const label: Record<Status, string> = { Ok: "Fine", Warn: "Costing performance", Info: "Worth knowing", Manual: "Check yourself", Error: "Couldn't check" };
</script>

<span class="mark {status}" title={label[status]} aria-label={label[status]}>{glyph[status]}</span>

<style>
  .mark {
    display: inline-grid;
    place-items: center;
    width: 22px;
    height: 22px;
    border-radius: 50%;
    font-family: var(--display);
    font-weight: 700;
    font-size: 13px;
    color: #fff;
  }
  .Ok {
    background: var(--ok);
  }
  .Warn {
    background: var(--warn);
  }
  .Info {
    background: var(--info);
  }
  .Manual {
    background: var(--manual);
  }
  .Error {
    background: var(--error);
  }
</style>
