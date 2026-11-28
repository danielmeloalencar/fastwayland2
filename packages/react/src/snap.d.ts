// TEMPORÁRIO (M0-01): somente contrato; a implementação chega na M2-08.
import type { Point, Rect, WindowState } from "./index";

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

export const snapLayouts: SnapLayout[];
export function zoneById(id: string): SnapZone;
export function resolveZone(zone: SnapZone, area: Rect, gap?: number): Rect;
export function zoneAt(
  pointer: Point,
  area: Rect,
  options?: { edge?: number; corner?: number },
): SnapTarget;
