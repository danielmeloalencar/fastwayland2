import { afterEach, expect, it, vi } from "vitest";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  vi.resetModules();
});

it("ResizeHandles publica regiões de moldura hit-only por borda", async () => {
  const sdk = await import("./index");
  sdk.applySnapshot({
    type: "snapshot",
    windows: [{
      id: "w1",
      appId: "org.kde.kate",
      decorations: "server",
      geometry: { x: 100, y: 100, width: 400, height: 300 },
    }],
  });
  const Decoration = () => createElement(sdk.ResizeHandles, { thickness: 6 });
  const html = renderToStaticMarkup(
    createElement(sdk.WindowLayer, { decoration: Decoration }),
  );
  for (const edge of ["top", "bottom", "left", "right", "top-left", "top-right", "bottom-left", "bottom-right"]) {
    expect(html).toContain(`data-fw-region="resize:w1:${edge}"`);
  }
  expect(html).toContain('data-fw-hit-only="true"');
  expect(html).toContain('data-fw-window="w1"');
  expect(html).toContain("cursor:nwse-resize");
});