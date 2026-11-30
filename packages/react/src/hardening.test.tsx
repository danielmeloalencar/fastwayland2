import { afterEach, expect, it, vi } from "vitest";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  vi.resetModules();
});

it("launch é um no-op avisado e nunca emite close nem outro comando", async () => {
  const sent: unknown[] = [];
  vi.stubGlobal("fw", { send: (message: unknown) => sent.push(message) });
  const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
  const sdk = await import("./index");
  const commands: unknown[] = [];
  const stop = sdk.onCommand((command) => commands.push(command));

  const Launch = () => {
    const shell = sdk.useShell();
    shell.launch("org.gnome.Nautilus");
    shell.launch("x-terminal-emulator");
    return null;
  };
  renderToStaticMarkup(createElement(Launch));
  renderToStaticMarkup(createElement(Launch));
  stop();

  expect(commands).toEqual([]);
  expect(sent).toEqual([]);
  expect(warn).toHaveBeenCalledTimes(1);
  expect(warn.mock.calls[0]?.[0]).toContain("useShell().launch");
});

it("avisos dos stubs são explícitos e deduplicados por módulo", async () => {
  const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
  const sdk = await import("./index");
  const captures: Array<(options: { target: "region" | "window" | "output" }) => Promise<string>> = [];
  const unlocks: Array<(password: string) => Promise<boolean>> = [];

  const Stubs = () => {
    sdk.useApps();
    sdk.useApps();
    sdk.useApp("app");
    sdk.useRecentApps(5);
    sdk.useTray();
    sdk.useTray();
    sdk.useKeybind("Super+A", () => {});
    sdk.useKeybind("Super+B", () => {});
    captures.push(sdk.useScreenshot().capture);
    unlocks.push(sdk.useSession().unlock);
    return null;
  };
  renderToStaticMarkup(createElement(Stubs));
  renderToStaticMarkup(createElement(Stubs));

  await Promise.all([
    ...captures.map((capture) => capture({ target: "output" })),
    ...unlocks.map((unlock) => unlock("senha")),
  ]);

  const messages = warn.mock.calls.map(([message]) => String(message));
  for (const api of [
    "useApps",
    "useApp",
    "useRecentApps",
    "useTray",
    "useKeybind",
    "useScreenshot().capture",
    "useSession().unlock",
  ]) {
    expect(messages.filter((message) => message.includes(`${api}:`)), api).toHaveLength(1);
  }
});
