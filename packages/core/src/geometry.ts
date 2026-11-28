export type Point = { x: number; y: number };
export type Rect = Point & { width: number; height: number };

export interface HitTestTarget {
  rect: Rect;
  inputRects?: readonly Rect[];
  passthrough?: boolean;
}

function hasArea(rect: Readonly<Rect>): boolean {
  return (
    Number.isFinite(rect.x) &&
    Number.isFinite(rect.y) &&
    Number.isFinite(rect.width) &&
    Number.isFinite(rect.height) &&
    rect.width > 0 &&
    rect.height > 0
  );
}

function copyRect(rect: Readonly<Rect>): Rect {
  return { x: rect.x, y: rect.y, width: rect.width, height: rect.height };
}

function pushRect(regions: Rect[], rect: Rect): void {
  if (hasArea(rect)) regions.push(rect);
}

/** Subtracts cutout from rect, returning disjoint rectangles in top, bottom, left, right order. */
export function subtractRect(rect: Readonly<Rect>, cutout: Readonly<Rect>): Rect[] {
  if (!hasArea(rect)) return [];
  if (!hasArea(cutout)) return [copyRect(rect)];

  const rectRight = rect.x + rect.width;
  const rectBottom = rect.y + rect.height;
  const left = Math.max(rect.x, cutout.x);
  const top = Math.max(rect.y, cutout.y);
  const right = Math.min(rectRight, cutout.x + cutout.width);
  const bottom = Math.min(rectBottom, cutout.y + cutout.height);

  if (left >= right || top >= bottom) return [copyRect(rect)];

  const regions: Rect[] = [];
  pushRect(regions, { x: rect.x, y: rect.y, width: rect.width, height: top - rect.y });
  pushRect(regions, { x: rect.x, y: bottom, width: rect.width, height: rectBottom - bottom });
  pushRect(regions, { x: rect.x, y: top, width: left - rect.x, height: bottom - top });
  pushRect(regions, { x: right, y: top, width: rectRight - right, height: bottom - top });
  return regions;
}

/** Returns the visible, non-overlapping parts of frame after subtracting each opaque rectangle above it. */
export function visibleRegions(
  frame: Readonly<Rect>,
  opaqueAbove: readonly Readonly<Rect>[],
): Rect[] {
  let regions = hasArea(frame) ? [copyRect(frame)] : [];
  for (const opaque of opaqueAbove) {
    regions = regions.flatMap((region) => subtractRect(region, opaque));
    if (regions.length === 0) break;
  }
  return regions;
}

function cssNumber(value: number): string {
  return String(Object.is(value, -0) ? 0 : value);
}

/** Builds a CSS clip-path containing all regions; the empty path paints no pixels. */
export function regionsToClipPath(regions: readonly Readonly<Rect>[]): string {
  const paths = regions.filter(hasArea).map((rect) => {
    const right = rect.x + rect.width;
    const bottom = rect.y + rect.height;
    return `M${cssNumber(rect.x)} ${cssNumber(rect.y)}H${cssNumber(right)}V${cssNumber(bottom)}H${cssNumber(rect.x)}Z`;
  });
  return `path(evenodd, "${paths.length > 0 ? paths.join(" ") : "M0 0Z"}")`;
}

function containsPoint(point: Readonly<Point>, rect: Readonly<Rect>): boolean {
  return (
    hasArea(rect) &&
    point.x >= rect.x &&
    point.x < rect.x + rect.width &&
    point.y >= rect.y &&
    point.y < rect.y + rect.height
  );
}

/** Finds the first hit in a top-first list. Explicit input rectangles replace the target bounds. */
export function hitTest<T extends HitTestTarget>(
  point: Readonly<Point>,
  targets: readonly T[],
): T | null {
  if (!Number.isFinite(point.x) || !Number.isFinite(point.y)) return null;

  for (const target of targets) {
    if (target.passthrough) continue;
    const inputRects = target.inputRects ?? [target.rect];
    if (inputRects.some((rect) => containsPoint(point, rect))) return target;
  }
  return null;
}
