import { afterEach, describe, expect, it } from "vitest";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { applySnapshot, Desktop, Layer, Lock, resetMockState, useSession } from "./index";

function SessionLabel() {
  const { locked, user } = useSession();
  return createElement("span", null, `${locked ? "locked" : "unlocked"}:${user.fullName}`);
}

afterEach(() => resetMockState());

describe("Lock", () => {
  it("não renderiza os filhos com a sessão destravada", () => {
    const html = renderToStaticMarkup(
      createElement(Lock, null, createElement("div", null, "segredo")),
    );
    expect(html).toBe("");
    expect(renderToStaticMarkup(createElement(SessionLabel))).toBe(
      "<span>unlocked:user</span>",
    );
  });

  it("renderiza os filhos quando o snapshot do compositor trava a sessão", () => {
    applySnapshot({ type: "snapshot", session: { locked: true, user: "daniel" } });
    const html = renderToStaticMarkup(
      createElement(Lock, null, createElement("div", null, "segredo")),
    );
    expect(html).toContain("segredo");
    expect(renderToStaticMarkup(createElement(SessionLabel))).toBe(
      "<span>locked:daniel</span>",
    );
  });
});

describe("Layer", () => {
  it("posiciona a layer bottom na base do output", () => {
    const html = renderToStaticMarkup(createElement(Layer, { position: "bottom" }, "barra"));
    expect(html).toContain('data-layer="bottom"');
    expect(html).toContain("position:absolute");
    expect(html).toMatch(/bottom:0(px)?/);
  });
});

describe("Desktop", () => {
  it("recorta o fundo onde há janela para o cliente aparecer", () => {
    applySnapshot({
      type: "snapshot",
      windows: [{
        id: "w1",
        appId: "app",
        geometry: { x: 100, y: 100, width: 200, height: 150 },
      }],
    });
    const html = renderToStaticMarkup(
      createElement(Desktop, null, createElement("div", null, "fundo")),
    );
    expect(html).toContain("clip-path");
    expect(html).toContain("path(evenodd");
    expect(html).toContain("M0 100H100V250H0Z");
    expect(html).toContain("M300 100H1280V250H300Z");
  });
});
