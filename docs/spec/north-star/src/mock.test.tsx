import { createElement } from "react";
import type * as React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it } from "vitest";
import {
  mockWindow,
  onCommand,
  resetMockState,
  setMockState,
  WindowLayer,
  type WindowState,
} from "fast-wayland";
import { DesktopProvider } from "./state/DesktopContext";
import { AppWindow } from "./windows/AppWindow";
import { Taskbar } from "./shell/Taskbar";

describe("north-star sobre o fw-mock", () => {
  beforeEach(() => {
    resetMockState();
    setMockState({
      outputs: [{
        id: "output-0", name: "Virtual", x: 0, y: 0, width: 1280, height: 800,
        scale: 1, refreshRate: 60, transform: 0, primary: true, enabled: true, focused: true,
        setScale() {}, setMode() {}, setPosition() {}, setPrimary() {}, setEnabled() {},
      }],
      workspaces: [{
        id: "ws-1", index: 0, outputId: "output-0", active: true,
        focus() {}, rename() {}, remove() {},
      }],
    });
  });

  it("renderiza AppWindow (SSD) e Taskbar sem Wayland", () => {
    mockWindow({
      id: "w1", appId: "org.gnome.TextEditor", title: "Editor", decorations: "server",
      geometry: { x: 40, y: 60, width: 400, height: 300 },
    });
    const markup = renderToStaticMarkup(
      createElement(
        DesktopProvider,
        null,
        createElement(Taskbar),
        createElement(WindowLayer, { decoration: AppWindow }),
      ),
    );
    expect(markup).toContain("fw-titlebar");
    expect(markup).toContain("Editor");
    expect(markup).toContain("taskbar");
  });

  it("janela CSD devolve só a superfície e comandos chegam ao mock", () => {
    const window = mockWindow({ id: "w2", appId: "org.gnome.Calculator", decorations: "client" });
    const commands: string[] = [];
    const off = onCommand((command) => commands.push(command.type));
    window.startMove();
    window.showMenu({ x: 5, y: 7 });
    off();
    expect(commands).toEqual(["startMove", "showMenu"]);

    const markup = renderToStaticMarkup(
      createElement(WindowLayer, { decoration: AppWindow }),
    );
    expect(markup).toContain("fw-surface");
    expect(markup).not.toContain("fw-titlebar");
  });

  it("mantém o tipo WindowState do contrato", () => {
    const window: WindowState = mockWindow({ id: "w3", appId: "demo" });
    expect(window.geometry.width).toBeGreaterThan(0);
    expect(typeof window.setGeometry).toBe("function");
  });
});
