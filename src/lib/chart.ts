// Frame-time chart: min/max decimation per pixel column and an ECG-paper style canvas.

export interface View {
  /** Visible time range, ms since the recording started. */
  x0: number;
  x1: number;
  /** Top of the y axis, ms of frame time. */
  yMax: number;
}

export interface Size {
  width: number;
  height: number;
}

/** First index with t[i] >= x (t sorted ascending). */
function lowerBound(t: Float64Array, x: number): number {
  let lo = 0;
  let hi = t.length;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    if (t[mid] < x) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}

/** Min and max frame time in each of `columns` columns between x0 and x1 (NaN where empty). */
export function decimate(t: Float64Array, y: Float32Array, x0: number, x1: number, columns: number) {
  const min = new Float32Array(columns).fill(NaN);
  const max = new Float32Array(columns).fill(NaN);
  const span = x1 - x0;
  if (span <= 0 || columns <= 0) return { min, max };
  const scale = columns / span;
  for (let i = lowerBound(t, x0); i < t.length && t[i] <= x1; i++) {
    const c = Math.min(columns - 1, Math.floor((t[i] - x0) * scale));
    const v = y[i];
    if (!(v >= min[c])) min[c] = v;
    if (!(v <= max[c])) max[c] = v;
  }
  return { min, max };
}

export const xToPx = (x: number, view: View, size: Size) => ((x - view.x0) / (view.x1 - view.x0)) * size.width;
export const pxToX = (px: number, view: View, size: Size) => view.x0 + (px / size.width) * (view.x1 - view.x0);

/** Index of the spike marker nearest to `px` within `tolerancePx`, or -1. */
export function hitSpike(spikes: number[], px: number, view: View, size: Size, tolerancePx = 6): number {
  let best = -1;
  let bestDist = tolerancePx + 1;
  spikes.forEach((s, i) => {
    const d = Math.abs(xToPx(s, view, size) - px);
    if (d <= tolerancePx && d < bestDist) {
      best = i;
      bestDist = d;
    }
  });
  return best;
}

export interface Palette {
  paper: string;
  minor: string;
  major: string;
  trace: string;
  spike: string;
  selected: string;
  label: string;
}

export const ecg: Palette = {
  paper: "#fdf1f0",
  minor: "#f6dcd9",
  major: "#eab9b4",
  trace: "#1a2436",
  spike: "#b8322f",
  selected: "#1e7f6b",
  label: "#8a5a56",
};

/** Draws grid, guide lines at 16.7 / 33.3 ms, the min/max trace and spike markers. */
export function drawChart(
  ctx: CanvasRenderingContext2D,
  data: { t: Float64Array; y: Float32Array },
  spikes: number[],
  selected: number,
  view: View,
  size: Size,
  p: Palette = ecg,
) {
  const { width: w, height: h } = size;
  const yPx = (ms: number) => h - (ms / view.yMax) * h;
  ctx.fillStyle = p.paper;
  ctx.fillRect(0, 0, w, h);

  // Paper grid: minor every 5 ms, major every 25 ms (vertical lines follow the same rhythm in px).
  ctx.lineWidth = 1;
  for (let ms = 0; ms <= view.yMax; ms += 5) {
    ctx.strokeStyle = ms % 25 === 0 ? p.major : p.minor;
    const y = Math.round(yPx(ms)) + 0.5;
    ctx.beginPath();
    ctx.moveTo(0, y);
    ctx.lineTo(w, y);
    ctx.stroke();
  }
  const step = Math.max(8, (5 / view.yMax) * h);
  for (let i = 0, x = 0; x <= w; i++, x = i * step) {
    ctx.strokeStyle = i % 5 === 0 ? p.major : p.minor;
    ctx.beginPath();
    ctx.moveTo(Math.round(x) + 0.5, 0);
    ctx.lineTo(Math.round(x) + 0.5, h);
    ctx.stroke();
  }

  // Guide lines: 60 fps and 30 fps frame budgets.
  ctx.font = "11px Bahnschrift, 'Segoe UI Variable Text', sans-serif";
  ctx.fillStyle = p.label;
  ctx.setLineDash([4, 4]);
  for (const [ms, text] of [
    [16.7, "16.7 ms (60 fps)"],
    [33.3, "33.3 ms (30 fps)"],
  ] as const) {
    if (ms > view.yMax) continue;
    const y = Math.round(yPx(ms)) + 0.5;
    ctx.strokeStyle = p.label;
    ctx.beginPath();
    ctx.moveTo(0, y);
    ctx.lineTo(w, y);
    ctx.stroke();
    ctx.fillText(text, 6, y - 4);
  }
  ctx.setLineDash([]);

  // Trace: one vertical min→max stroke per column, joined to the next column.
  const cols = Math.max(1, Math.floor(w));
  const { min, max } = decimate(data.t, data.y, view.x0, view.x1, cols);
  ctx.strokeStyle = p.trace;
  ctx.lineWidth = 1.25;
  ctx.beginPath();
  let started = false;
  for (let c = 0; c < cols; c++) {
    if (Number.isNaN(max[c])) continue;
    const x = c + 0.5;
    const top = yPx(Math.min(max[c], view.yMax));
    const bottom = yPx(Math.min(min[c], view.yMax));
    if (!started) {
      ctx.moveTo(x, bottom);
      started = true;
    } else {
      ctx.lineTo(x, bottom);
    }
    ctx.lineTo(x, top);
  }
  ctx.stroke();

  // Spike markers along the top edge.
  spikes.forEach((s, i) => {
    if (s < view.x0 || s > view.x1) return;
    const x = Math.round(xToPx(s, view, size)) + 0.5;
    ctx.strokeStyle = i === selected ? p.selected : p.spike;
    ctx.fillStyle = ctx.strokeStyle;
    ctx.lineWidth = i === selected ? 2 : 1;
    ctx.globalAlpha = 0.35;
    ctx.beginPath();
    ctx.moveTo(x, 10);
    ctx.lineTo(x, h);
    ctx.stroke();
    ctx.globalAlpha = 1;
    ctx.beginPath();
    ctx.moveTo(x - 5, 0);
    ctx.lineTo(x + 5, 0);
    ctx.lineTo(x, 9);
    ctx.closePath();
    ctx.fill();
  });
}
