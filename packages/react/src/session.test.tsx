import { afterEach, describe, expect, it } from "vitest";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { applySnapshot, Desktop, Layer, Lock, Overlay, receiveEvent, resetMockState, useSession, useWorkArea, Window, WindowLayer } from "./index";

function SessionLabel() {
  const { locked, user } = useSession();
  return createElement("span", null, `${locked ? "locked" : "unlocked"}:${user.fullName}`);
}

function WorkAreaLabel() {
  const area = useWorkArea();
  return createElement("span", null, `${area.x},${area.y},${area.width},${area.height}`);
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

describe("regiões da ADR-007", () => {
  it("publica o fundo sem clip-path de oclusão", () => {
    const html = renderToStaticMarkup(
      createElement(Desktop, null, createElement("div", null, "fundo")),
    );
    expect(html).toContain('data-fw-region="background:output-0"');
    expect(html).toContain('data-fw-kind="background"');
    expect(html).not.toContain("clip-path");
  });

  it("associa moldura e superfície à janela, deixando o cliente receber input", () => {
    applySnapshot({
      type: "snapshot",
      windows: [{
        id: "w1",
        appId: "app",
        geometry: { x: 100, y: 100, width: 200, height: 150 },
      }],
    });
    const Decoration = () => createElement(
      Window.Frame,
      { radius: 8, shadow: "lg" },
      createElement(Window.Surface),
    );
    const html = renderToStaticMarkup(createElement(WindowLayer, { decoration: Decoration }));
    expect(html).toContain('data-fw-region="frame:w1"');
    expect(html).toContain('data-fw-region="surface:w1"');
    expect(html).toContain('data-fw-window="w1"');
    expect(html).toContain('data-fw-passthrough="true"');
    expect(html).toContain("height:150px");
    expect(html).toContain("bottom:0");
    expect(html).toContain('data-fw-radius="8"');
    expect(html).toContain("border-radius:8px");
    expect(html).toContain("overflow:hidden");
    expect(html).toContain("box-shadow:");
    expect(html).not.toContain("clip-path");
  });

  it("separa o backdrop de input dos cartões desenhados acima das janelas", () => {
    const html = renderToStaticMarkup(
      createElement(Overlay, { onDismiss() {} }, createElement("section", null, "painel")),
    );
    expect(html).toContain('data-fw-hit-only="true"');
    expect(html).toContain("position:absolute");
    expect(html).toContain("inset:0");
  });

  it("esconde a janela no DOM depois que o compositor copia a moldura do grab", () => {
    applySnapshot({
      type: "snapshot",
      windows: [{
        id: "w1",
        appId: "app",
        geometry: { x: 100, y: 120, width: 200, height: 150 },
      }],
    });
    const Decoration = () => createElement(Window.Frame, null, createElement(Window.Surface));
    receiveEvent({ type: "event", event: "grab", window: "w1", kind: "move", phase: "start" });
    receiveEvent({ type: "event", event: "grab", window: "w1", kind: "move", phase: "snapshot" });
    const html = renderToStaticMarkup(createElement(WindowLayer, { decoration: Decoration }));
    expect(html).toContain("left:100px");
    expect(html).toContain("visibility:hidden");

    receiveEvent({ type: "event", event: "grab", window: "w1", kind: "move", phase: "end" });
    const restored = renderToStaticMarkup(createElement(WindowLayer, { decoration: Decoration }));
    expect(restored).not.toContain("visibility:hidden");
  });

  it("mantém a região da janela minimizada até o compositor copiar a moldura", () => {
    applySnapshot({
      type: "snapshot",
      windows: [{ id: "w1", appId: "app", minimized: true, geometry: { x: 10, y: 20, width: 200, height: 150 } }],
    });
    const Decoration = () => createElement(Window.Frame, null, createElement(Window.Surface));
    const before = renderToStaticMarkup(createElement(WindowLayer, { decoration: Decoration }));
    expect(before).toContain('data-fw-region="frame:w1"');
    expect(before).not.toContain("visibility:hidden");

    receiveEvent({ type: "event", event: "frameCaptured", window: "w1" });
    const hidden = renderToStaticMarkup(createElement(WindowLayer, { decoration: Decoration }));
    expect(hidden).toContain("visibility:hidden");

    applySnapshot({
      type: "snapshot",
      windows: [{ id: "w1", appId: "app", minimized: false, geometry: { x: 10, y: 20, width: 200, height: 150 } }],
    });
    const restored = renderToStaticMarkup(createElement(WindowLayer, { decoration: Decoration }));
    expect(restored).not.toContain("visibility:hidden");
  });

  it("publica Window.Preview como overlay mirror do cliente", () => {
    const html = renderToStaticMarkup(createElement(Window.Preview, { window: "w1" }));
    expect(html).toContain('data-fw-kind="overlay"');
    expect(html).toContain('data-fw-window="w1"');
    expect(html).toContain('data-fw-region="preview:w1:');
    const styled = renderToStaticMarkup(createElement(Window.Preview, {
      window: "w1",
      style: { background: "orange" },
    }));
    expect(styled).toContain("background:orange");
  });

  it("marca layers como overlays e preserva passthrough", () => {
    const html = renderToStaticMarkup(createElement(Layer, { position: "fill", passthrough: true }));
    expect(html).toContain('data-fw-kind="overlay"');
    expect(html).toContain('data-fw-passthrough="true"');
    expect(html).toContain('data-fw-exclusive-zone="0"');
  });

  it("expõe a área útil publicada pelo compositor", () => {
    applySnapshot({
      type: "snapshot",
      workArea: { x: 0, y: 0, width: 1280, height: 752 },
    });
    expect(renderToStaticMarkup(createElement(WorkAreaLabel))).toBe(
      "<span>0,0,1280,752</span>",
    );
  });
});
