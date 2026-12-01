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

it("esconde a moldura só entre o snapshot e o resume de um resize e confirma ao compositor", async () => {
  const sent: unknown[] = [];
  vi.stubGlobal("fw", { send: (message: unknown) => sent.push(message) });
  vi.resetModules();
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
  const Decoration = () => createElement(sdk.Window.Frame, null, createElement(sdk.Window.Surface));
  const render = () => renderToStaticMarkup(
    createElement(sdk.WindowLayer, { decoration: Decoration }),
  );
  const grab = (phase: "start" | "snapshot" | "resume" | "end") => sdk.receiveEvent({
    type: "event",
    event: "grab",
    window: "w1",
    kind: "resize",
    edge: "right",
    pointer: { x: 0, y: 0 },
    output_id: "output-0",
    cancelled: false,
    phase,
  });

  grab("start");
  expect(render()).not.toContain("visibility:hidden");
  grab("snapshot");
  // Moldura escondida: o compositor captura a página sem ela no próximo commit.
  expect(render()).toContain("visibility:hidden");
  expect(sent).toEqual(expect.arrayContaining([
    expect.objectContaining({
      type: "command",
      command: expect.objectContaining({ type: "grabHidden", window: "w1" }),
    }),
  ]));
  grab("resume");
  expect(render()).not.toContain("visibility:hidden");
  grab("end");
  expect(render()).not.toContain("visibility:hidden");
});