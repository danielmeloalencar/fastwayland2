import { afterEach, expect, it, vi } from "vitest";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import type { Output } from "./index";

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  vi.resetModules();
});

function output(id: string, x: number): Output {
  return {
    id, name: id, x, y: 0, width: 1280, height: 800, scale: 1,
    refreshRate: 60, transform: 0, primary: x === 0, enabled: true, focused: x === 0,
    setScale() {}, setMode() {}, setPosition() {}, setPrimary() {}, setEnabled() {},
  };
}

it("Outputs renderiza só o output da página quando o host injeta __fwOutputId", async () => {
  vi.stubGlobal("__fwOutputId", "DP-3");
  const sdk = await import("./index");
  sdk.applySnapshot({
    type: "snapshot",
    outputs: [output("HDMI-A-1", 0), output("DP-3", 1280)],
  });
  const Label = () => createElement("i", null, sdk.useOutput().id);
  const html = renderToStaticMarkup(createElement(sdk.Outputs, null, createElement(Label)));
  expect(html).toBe("<div class=\"fw-outputs\" style=\"position:absolute;inset:0\"><i>DP-3</i></div>");
});

it("sem __fwOutputId a página renderiza todos os outputs (host único/mock)", async () => {
  const sdk = await import("./index");
  sdk.applySnapshot({
    type: "snapshot",
    outputs: [output("HDMI-A-1", 0), output("DP-3", 1280)],
  });
  const Label = () => createElement("i", null, sdk.useOutput().id);
  const html = renderToStaticMarkup(createElement(sdk.Outputs, null, createElement(Label)));
  expect(html).toContain("<i>HDMI-A-1</i>");
  expect(html).toContain("<i>DP-3</i>");
});