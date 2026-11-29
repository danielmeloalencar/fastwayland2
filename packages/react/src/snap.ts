import type { Point, Rect, WindowState } from "./types.js";

export interface SnapZone {
  id: string;
  frac: Rect;
  tiled: WindowState["tiled"];
}

export interface SnapLayout {
  id: string;
  zones: SnapZone[];
}

export type SnapTarget =
  | { kind: "zone"; zone: SnapZone }
  | { kind: "maximize" }
  | null;

const zone = (id: string, x: number, y: number, width: number, height: number, tiled?: Partial<WindowState["tiled"]>): SnapZone => ({
  id,
  frac: { x, y, width, height },
  tiled: { left: false, right: false, top: false, bottom: false, ...tiled },
});

export const snapLayouts: SnapLayout[] = [
  { id: "halves", zones: [
    zone("halves/left", 0, 0, 0.5, 1, { left: true }),
    zone("halves/right", 0.5, 0, 0.5, 1, { right: true }),
  ] },
  { id: "main-left", zones: [
    zone("main-left/main", 0, 0, 0.66, 1, { left: true }),
    zone("main-left/stack", 0.66, 0, 0.34, 0.5, { right: true, top: true }),
    zone("main-left/stack2", 0.66, 0.5, 0.34, 0.5, { right: true, bottom: true }),
  ] },
  { id: "quarters", zones: [
    zone("quarters/top-left", 0, 0, 0.5, 0.5),
    zone("quarters/top-right", 0.5, 0, 0.5, 0.5),
    zone("quarters/bottom-left", 0, 0.5, 0.5, 0.5),
    zone("quarters/bottom-right", 0.5, 0.5, 0.5, 0.5),
  ] },
];

export function zoneById(id: string): SnapZone {
  for (const layout of snapLayouts) {
    const found = layout.zones.find((entry) => entry.id === id);
    if (found) return found;
  }
  return snapLayouts[0].zones[0];
}

export function resolveZone(target: SnapZone, area: Rect, gap = 0): Rect {
  return {
    x: area.x + target.frac.x * area.width + gap,
    y: area.y + target.frac.y * area.height + gap,
    width: Math.max(0, target.frac.width * area.width - 2 * gap),
    height: Math.max(0, target.frac.height * area.height - 2 * gap),
  };
}

export function zoneAt(pointer: Point, area: Rect, options?: { edge?: number; corner?: number }): SnapTarget {
  const edge = options?.edge ?? 0;
  const corner = options?.corner ?? 0;
  const inside = pointer.x >= area.x && pointer.x <= area.x + area.width
    && pointer.y >= area.y && pointer.y <= area.y + area.height;
  if (!inside) return null;
  if (pointer.x <= area.x + corner && pointer.y <= area.y + corner) return { kind: "zone", zone: zoneById("quarters/top-left") };
  if (pointer.x >= area.x + area.width - corner && pointer.y <= area.y + corner) return { kind: "zone", zone: zoneById("quarters/top-right") };
  if (pointer.y <= area.y + edge) return { kind: "maximize" };
  if (pointer.x <= area.x + edge) return { kind: "zone", zone: zoneById("halves/left") };
  if (pointer.x >= area.x + area.width - edge) return { kind: "zone", zone: zoneById("halves/right") };
  return null;
}
