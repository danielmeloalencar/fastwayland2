import type { Layout, Rect } from "./types.js";

export function defineLayout(layout: Layout): Layout {
  return layout;
}

export function floating(): Layout {
  return ({ windows }) => {
    const result: Record<string, Rect> = {};
    windows.forEach((window, index) => {
      result[window.id] = {
        x: window.geometry.x,
        y: window.geometry.y,
        width: window.geometry.width,
        height: window.geometry.height,
      };
      void index;
    });
    return result;
  };
}

export function tiling({ gaps }: { gaps: number }): Layout {
  return ({ windows, area }) => {
    const result: Record<string, Rect> = {};
    if (windows.length === 0) return result;
    const width = (area.width - gaps * (windows.length + 1)) / windows.length;
    windows.forEach((window, index) => {
      result[window.id] = {
        x: area.x + gaps + index * (width + gaps),
        y: area.y + gaps,
        width: Math.max(0, width),
        height: Math.max(0, area.height - 2 * gaps),
      };
    });
    return result;
  };
}

export function bsp({ gaps, ratio = 0.5 }: { gaps: number; ratio?: number }): Layout {
  return ({ windows, area }) => {
    const result: Record<string, Rect> = {};
    let bounds = { ...area };
    windows.forEach((window, index) => {
      if (index === windows.length - 1) {
        result[window.id] = bounds;
        return;
      }
      const split = index % 2 === 0 ? "x" : "y";
      const size = split === "x" ? bounds.width : bounds.height;
      const first = size * ratio - gaps / 2;
      if (split === "x") {
        result[window.id] = { ...bounds, width: Math.max(0, first) };
        bounds = { x: bounds.x + first + gaps, y: bounds.y, width: Math.max(0, bounds.width - first - gaps), height: bounds.height };
      } else {
        result[window.id] = { ...bounds, height: Math.max(0, first) };
        bounds = { x: bounds.x, y: bounds.y + first + gaps, width: bounds.width, height: Math.max(0, bounds.height - first - gaps) };
      }
    });
    return result;
  };
}
