// TEMPORÁRIO (M0-01): somente contrato; a implementação chega na M2-08.
import type { Layout } from "./index";

export function floating(): Layout;
export function tiling(options: { gaps: number }): Layout;
export function bsp(options: { gaps: number; ratio?: number }): Layout;
export function defineLayout(layout: Layout): Layout;
