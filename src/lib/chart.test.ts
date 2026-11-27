import { describe, expect, it } from "vitest";
import { decimate, hitSpike } from "./chart";

describe("decimate", () => {
  it("keeps extremes per column", () => {
    const n = 1000;
    const t = new Float64Array(n);
    const y = new Float32Array(n);
    for (let i = 0; i < n; i++) {
      t[i] = i * 10;
      y[i] = 16.7;
    }
    y[500] = 97;
    y[501] = 3;
    const { min, max } = decimate(t, y, 0, 10_000, 100);
    const col = Math.floor((500 * 10) / 100);
    expect(max[col]).toBeCloseTo(97);
    expect(min[col]).toBeCloseTo(3);
    expect(max[col + 10]).toBeCloseTo(16.7);
    expect(max.length).toBe(100);
  });

  it("marks columns without data as NaN and ignores points outside the view", () => {
    const t = new Float64Array([0, 10, 5000]);
    const y = new Float32Array([16, 200, 16]);
    const { max } = decimate(t, y, 20, 120, 10);
    expect(Number.isNaN(max[0])).toBe(true);
    expect(Array.from(max).some((v) => v === 200)).toBe(false);
  });

  it("handles 1.55M points under 50 ms", () => {
    const n = 1_550_000;
    const t = new Float64Array(n);
    const y = new Float32Array(n);
    for (let i = 0; i < n; i++) {
      t[i] = i * 6.94;
      y[i] = 6.94 + (i % 97 === 0 ? 30 : 0);
    }
    const start = performance.now();
    decimate(t, y, 0, t[n - 1], 1200);
    expect(performance.now() - start).toBeLessThan(50);
  });
});

describe("hitSpike", () => {
  const view = { x0: 0, x1: 10_000, yMax: 100 };
  const size = { width: 1000, height: 300 };
  const spikes = [2_000, 7_500];

  it("finds the marker within tolerance", () => {
    expect(hitSpike(spikes, 204, view, size)).toBe(0);
    expect(hitSpike(spikes, 746, view, size)).toBe(1);
  });

  it("returns -1 outside the tolerance", () => {
    expect(hitSpike(spikes, 220, view, size)).toBe(-1);
    expect(hitSpike([], 200, view, size)).toBe(-1);
  });
});
