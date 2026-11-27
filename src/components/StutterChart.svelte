<script lang="ts">
  import { onMount } from "svelte";
  import { drawChart, hitSpike, pxToX, type View } from "../lib/chart";
  import type { SessionRecord } from "../lib/types";

  let { record, selected = $bindable(-1) }: { record: SessionRecord; selected?: number } = $props();

  let wrap: HTMLDivElement;
  let canvas: HTMLCanvasElement;
  let width = $state(800);
  const height = 300;

  const data = $derived.by(() => {
    const n = record.frames.length;
    const t = new Float64Array(n);
    const y = new Float32Array(n);
    record.frames.forEach((f, i) => {
      t[i] = f.t_ms;
      y[i] = f.frame_ms;
    });
    return { t, y };
  });
  const spikes = $derived(record.analysis.spikes.map((s) => s.t_ms));
  const end = $derived(record.frames.length ? record.frames[record.frames.length - 1].t_ms : 1000);
  const tallest = $derived(record.analysis.spikes.reduce((m, s) => Math.max(m, s.frame_ms), record.analysis.summary.p99_ms));
  const yMax = $derived(Math.min(250, Math.max(40, Math.ceil((tallest * 1.15) / 10) * 10)));

  let view = $state<View>({ x0: 0, x1: 1000, yMax: 50 });
  let lastRecord: SessionRecord | null = null;
  $effect(() => {
    if (record !== lastRecord) {
      lastRecord = record;
      view = { x0: 0, x1: end, yMax };
    }
  });

  // Resizing the backing store clears it, so only do it when the size actually changes.
  $effect(() => {
    if (!canvas) return;
    const dpr = window.devicePixelRatio || 1;
    canvas.width = Math.floor(width * dpr);
    canvas.height = Math.floor(height * dpr);
    canvas.getContext("2d")?.setTransform(dpr, 0, 0, dpr, 0, 0);
    schedule();
  });

  // Redraw at most once per frame, however many wheel or pointer events arrive.
  let frame = 0;
  function schedule() {
    if (frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      const ctx = canvas?.getContext("2d");
      if (ctx) drawChart(ctx, data, spikes, selected, view, { width, height });
    });
  }

  $effect(() => {
    void [data, spikes, selected, view];
    schedule();
  });

  onMount(() => {
    const ro = new ResizeObserver(([e]) => (width = Math.max(200, Math.floor(e.contentRect.width))));
    ro.observe(wrap);
    return () => ro.disconnect();
  });

  function zoom(factor: number, atPx: number) {
    const size = { width, height };
    const at = pxToX(atPx, view, size);
    const span = Math.min(end, Math.max(500, (view.x1 - view.x0) * factor));
    let x0 = at - (atPx / width) * span;
    x0 = Math.max(0, Math.min(x0, end - span));
    view = { ...view, x0, x1: x0 + span };
  }

  let drag: { px: number; x0: number; moved: boolean } | null = null;

  function down(e: PointerEvent) {
    drag = { px: e.offsetX, x0: view.x0, moved: false };
    canvas.setPointerCapture(e.pointerId);
  }

  function move(e: PointerEvent) {
    if (!drag) return;
    const dx = e.offsetX - drag.px;
    if (Math.abs(dx) > 3) drag.moved = true;
    if (!drag.moved) return;
    const span = view.x1 - view.x0;
    const x0 = Math.max(0, Math.min(end - span, drag.x0 - (dx / width) * span));
    view = { ...view, x0, x1: x0 + span };
  }

  function up(e: PointerEvent) {
    if (drag && !drag.moved) {
      const hit = hitSpike(spikes, e.offsetX, view, { width, height }, 8);
      if (hit >= 0) selected = hit;
    }
    drag = null;
  }

  // Keep the selected spike in view.
  $effect(() => {
    const s = spikes[selected];
    if (s === undefined || (s >= view.x0 && s <= view.x1)) return;
    const span = view.x1 - view.x0;
    const x0 = Math.max(0, Math.min(end - span, s - span / 2));
    view = { ...view, x0, x1: x0 + span };
  });

  const secs = (ms: number) => (ms / 1000).toFixed(ms < 10_000 ? 1 : 0);
</script>

<div class="chart" bind:this={wrap}>
  <div class="plot" role="img" aria-label="Frame times over the session with {spikes.length} spikes marked. The table of spikes below lists the same moments.">
    <canvas
      bind:this={canvas}
      style="height: {height}px"
      onwheel={(e) => {
        e.preventDefault();
        zoom(e.deltaY > 0 ? 1.25 : 0.8, e.offsetX);
      }}
      onpointerdown={down}
      onpointermove={move}
      onpointerup={up}
      ondblclick={() => (view = { x0: 0, x1: end, yMax })}
    ></canvas>
  </div>
  <div class="axis">
    <span>{secs(view.x0)} s</span>
    <span class="muted">Scroll to zoom, drag to move, click a red marker to see its cause.</span>
    <span>{secs(view.x1)} s</span>
  </div>
</div>

<style>
  .chart {
    width: 100%;
  }
  canvas {
    display: block;
    width: 100%;
    border: 1px solid #eab9b4;
    border-radius: 4px;
    cursor: crosshair;
    touch-action: none;
  }
  .axis {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: 12px;
    margin-top: 4px;
    font-family: var(--display);
    font-size: 12px;
  }
</style>
