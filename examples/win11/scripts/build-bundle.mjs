// Transforma o dist do Vite em um único index.html servível por fw://.
import { readFileSync, writeFileSync, mkdirSync, readdirSync } from "node:fs";
import { join } from "node:path";

const root = new URL("..", import.meta.url).pathname;
const dist = join(root, "dist");
let html = readFileSync(join(dist, "index.html"), "utf8");
const assets = join(dist, "assets");

if (existsDir(assets)) {
  for (const name of readdirSync(assets)) {
    const path = join(assets, name);
    if (name.endsWith(".js")) {
      const code = readFileSync(path, "utf8");
      // Função de substituição: `$` no JS minificado não pode ser tratado
      // como `$&`/`$'` por String.replace.
      // Vite coloca o módulo no <head>; um script clássico inline executa
      // imediatamente, quando `document.body` ainda é null. Move para o fim
      // do <body> para o mount do React encontrar o documento completo.
      html = html.replace(/<script[^>]*src="[^"]*"[^>]*><\/script>/g, "");
      html = html.replace(
        /<\/body>/,
        () => `<script>${code}</script></body>`,
      );
    } else if (name.endsWith(".css")) {
      const css = readFileSync(path, "utf8");
      html = html.replace(
        /<link[^>]*rel="stylesheet"[^>]*>/g,
        () => `<style>${css}</style>`,
      );
    }
  }
}

const out = join(root, "bundle");
mkdirSync(out, { recursive: true });
writeFileSync(join(out, "index.html"), html);
console.log(`bundle fw:// gerado: ${join(out, "index.html")}`);

function existsDir(path) {
  try {
    return readdirSync(path).length >= 0;
  } catch {
    return false;
  }
}
