import { describe, expect, it } from "vitest";
import * as core from "@fast-wayland/core";
import { hitTest, regionsToClipPath, subtractRect, visibleRegions } from "./index.js";

describe("core geometry equivalents", () => {
  it("re-exports the deterministic core implementations", () => {
    expect(subtractRect).toBe(core.subtractRect);
    expect(visibleRegions).toBe(core.visibleRegions);
    expect(regionsToClipPath).toBe(core.regionsToClipPath);
    expect(hitTest).toBe(core.hitTest);
  });

  it("supports the same occlusion and top-first hit-test flow", () => {
    const frame = { x: 0, y: 0, width: 80, height: 80 };
    const visible = visibleRegions(frame, [{ x: 20, y: 20, width: 40, height: 40 }]);
    expect(visible.reduce((sum, rect) => sum + rect.width * rect.height, 0)).toBe(4800);
    expect(regionsToClipPath(visible)).toMatch(/^path\(evenodd, "/);

    const window = { id: "window", rect: frame };
    const overlay = { id: "overlay", rect: frame, passthrough: true };
    expect(hitTest({ x: 10, y: 10 }, [overlay, window])).toBe(window);
  });
});
