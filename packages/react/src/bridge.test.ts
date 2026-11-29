import { afterEach, expect, it, vi } from "vitest";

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
  fw?.send?.({ type: "holes", output_id: "output-0", regions: [], mirror: [] });

  expect(posted).toEqual([
    '{"type":"holes","output_id":"output-0","regions":[],"mirror":[]}',
  ]);
});
