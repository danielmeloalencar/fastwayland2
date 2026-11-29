import { defineConfig } from "vite";

// O host WebKit só serve arquivos locais de `fw://` (um bundle por output).
// O build gera arquivos separados; `scripts/build-bundle.mjs` os inlining em
// `bundle/index.html` para que o CSP restritivo funcione sem rede.
export default defineConfig({
  base: "./",
  build: {
    outDir: "dist",
    emptyOutDir: true,
    cssCodeSplit: false,
    assetsInlineLimit: 100_000_000,
  },
});
