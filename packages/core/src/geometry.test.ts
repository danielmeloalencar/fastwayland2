import { describe, expect, it } from "vitest";
import {
  hitTest,
  regionsToClipPath,
  subtractRect,
  visibleRegions,
  type Rect,
} from "./index.js";

function area(rect: Rect): number {
  return rect.width * rect.height;
}

function intersectionArea(a: Rect, b: Rect): number {
  const width = Math.max(0, Math.min(a.x + a.width, b.x + b.width) - Math.max(a.x, b.x));
  const height = Math.max(0, Math.min(a.y + a.height, b.y + b.height) - Math.max(a.y, b.y));
  return width * height;
}

describe("subtractRect", () => {
  it("returns the original rectangle when there is no intersection", () => {
    const rect = { x: 0, y: 0, width: 20, height: 20 };
    const result = subtractRect(rect, { x: 30, y: 30, width: 5, height: 5 });
    expect(result).toEqual([rect]);
    expect(result[0]).not.toBe(rect);
  });

  it("splits an interior cutout into four disjoint rectangles", () => {
    expect(
      subtractRect(
        { x: 0, y: 0, width: 100, height: 80 },
        { x: 20, y: 20, width: 30, height: 20 },
      ),
    ).toEqual([
      { x: 0, y: 0, width: 100, height: 20 },
      { x: 0, y: 40, width: 100, height: 40 },
      { x: 0, y: 20, width: 20, height: 20 },
      { x: 50, y: 20, width: 50, height: 20 },
    ]);
  });

  it("handles partial cuts and empty rectangles", () => {
    expect(
      subtractRect(
        { x: 0, y: 0, width: 100, height: 80 },
        { x: -10, y: 10, width: 30, height: 30 },
      ),
    ).toEqual([
      { x: 0, y: 0, width: 100, height: 10 },
      { x: 0, y: 40, width: 100, height: 40 },
      { x: 20, y: 10, width: 80, height: 30 },
    ]);
    expect(subtractRect({ x: 0, y: 0, width: 0, height: 10 }, { x: 0, y: 0, width: 1, height: 1 })).toEqual([]);
    expect(subtractRect({ x: 0, y: 0, width: 10, height: 10 }, { x: 0, y: 0, width: 0, height: 10 })).toEqual([
      { x: 0, y: 0, width: 10, height: 10 },
    ]);
  });
});

describe("visibleRegions", () => {
  it("sequentially subtracts three overlapping windows without overlapping results", () => {
    const frame = { x: 0, y: 0, width: 100, height: 100 };
    const opaqueAbove = [
      { x: 10, y: 10, width: 50, height: 50 },
      { x: 40, y: 40, width: 50, height: 50 },
      { x: 0, y: 0, width: 20, height: 100 },
    ];
    const regions = visibleRegions(frame, opaqueAbove);

    expect(regions.reduce((total, region) => total + area(region), 0)).toBe(3900);
    for (const region of regions) {
      for (const opaque of opaqueAbove) expect(intersectionArea(region, opaque)).toBe(0);
    }
    for (let i = 0; i < regions.length; i += 1) {
      for (let j = i + 1; j < regions.length; j += 1) {
        expect(intersectionArea(regions[i], regions[j])).toBe(0);
      }
    }
  });

  it("returns no regions after a total cut", () => {
    expect(
      visibleRegions(
        { x: 10, y: 10, width: 30, height: 30 },
        [{ x: 0, y: 0, width: 100, height: 100 }],
      ),
    ).toEqual([]);
  });
});

describe("regionsToClipPath", () => {
  it("creates one evenodd path with a subpath per region", () => {
    expect(
      regionsToClipPath([
        { x: 0, y: 0, width: 10, height: 10 },
        { x: 20, y: 20, width: 10, height: 20 },
      ]),
    ).toBe('path(evenodd, "M0 0H10V10H0Z M20 20H30V40H20Z")');
  });

  it("uses a valid empty path when every pixel is occluded", () => {
    expect(regionsToClipPath([])).toBe('path(evenodd, "M0 0Z")');
    expect(regionsToClipPath([{ x: 0, y: 0, width: 0, height: 10 }])).toBe(
      'path(evenodd, "M0 0Z")',
    );
  });
});

describe("hitTest", () => {
  const bottom = { id: "bottom", rect: { x: 0, y: 0, width: 100, height: 100 } };
  const middle = { id: "middle", rect: { x: 10, y: 10, width: 50, height: 50 } };
  const top = { id: "top", rect: { x: 40, y: 40, width: 50, height: 50 } };
  const overlay = {
    id: "overlay",
    rect: { x: 0, y: 0, width: 100, height: 100 },
    inputRects: [{ x: 80, y: 0, width: 20, height: 20 }],
  };
  const targets = [overlay, top, middle, bottom];

  it("respects top-first order across three windows and an overlay", () => {
    expect(hitTest({ x: 85, y: 5 }, targets)).toBe(overlay);
    expect(hitTest({ x: 50, y: 50 }, targets)).toBe(top);
    expect(hitTest({ x: 20, y: 20 }, targets)).toBe(middle);
    expect(hitTest({ x: 5, y: 5 }, targets)).toBe(bottom);
    expect(hitTest({ x: 120, y: 120 }, targets)).toBeNull();
  });

  it("supports passthrough and explicit input rectangles", () => {
    expect(
      hitTest({ x: 50, y: 50 }, [
        { ...overlay, inputRects: undefined, passthrough: true },
        top,
        middle,
        bottom,
      ]),
    ).toBe(top);

    const restricted = {
      rect: { x: 0, y: 0, width: 100, height: 100 },
      inputRects: [{ x: 0, y: 0, width: 10, height: 10 }],
    };
    expect(hitTest({ x: 5, y: 5 }, [restricted])).toBe(restricted);
    expect(hitTest({ x: 10, y: 10 }, [restricted])).toBeNull();
    expect(hitTest({ x: 5, y: 5 }, [{ ...restricted, inputRects: [] }])).toBeNull();
  });
});
