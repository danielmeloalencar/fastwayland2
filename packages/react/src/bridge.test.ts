import { afterEach, expect, it, vi } from "vitest";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";

afterEach(() => {
  vi.unstubAllGlobals();
  vi.resetModules();
});

it("instala fw.send automaticamente quando o WebKit expõe o handler", async () => {
  const posted: string[] = [];
  vi.stubGlobal("window", {
    webkit: {
      messageHandlers: {
        fw: { postMessage: (value: string) => posted.push(value) },
      },
    },
  });
  vi.resetModules();
  await import("./index");

  const fw = (globalThis as {
    window?: { fw?: { send?: (message: unknown) => void } };
  }).window?.fw;
  fw?.send?.({ type: "regions", output_id: "output-0", regions: [] });

  expect(posted).toEqual([
    '{"type":"regions","output_id":"output-0","regions":[]}',
  ]);
});

it("envia comandos das decorações ao compositor pelo fw.send", async () => {
  const sent: unknown[] = [];
  vi.stubGlobal("fw", { send: (message: unknown) => sent.push(message) });
  vi.resetModules();
  const sdk = await import("./index");
  sdk.applySnapshot({
    type: "snapshot",
    windows: [{
      id: "w1",
      appId: "app",
      title: "App",
      geometry: { x: 10, y: 20, width: 300, height: 200 },
      decorations: "server",
    }],
  });
  const Close = () => {
    sdk.useWindow().close();
    return null;
  };
  renderToStaticMarkup(createElement(sdk.WindowLayer, { decoration: Close }));
  expect(sent).toEqual(expect.arrayContaining([
    expect.objectContaining({
      type: "command",
      command: expect.objectContaining({ type: "close", window: "w1" }),
    }),
  ]));
});

it("desenha glifos padrão nos botões da moldura quando o tema não fornece filhos", async () => {
  vi.resetModules();
  const sdk = await import("./index");
  sdk.applySnapshot({
    type: "snapshot",
    windows: [{
      id: "w1",
      appId: "app",
      title: "App",
      geometry: { x: 10, y: 20, width: 300, height: 200 },
      decorations: "server",
    }],
  });
  const Buttons = () => createElement(
    "div",
    null,
    createElement(sdk.WindowButton, { action: "minimize" }),
    createElement(sdk.WindowButton, { action: "maximize" }),
    createElement(sdk.WindowButton, { action: "close" }),
  );
  const html = renderToStaticMarkup(
    createElement(sdk.WindowLayer, { decoration: Buttons }),
  );
  expect(html).toContain("data-fw-window-button=\"close\"");
  expect(html).toContain("×");
  expect(html).toContain("□");
});
