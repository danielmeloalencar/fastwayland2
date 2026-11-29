import { defineDesktop } from "fast-wayland";

export default defineDesktop({
  id: "com.example.win11style",
  name: "Desktop estilo Windows 11",

  // "auto" respeita o cliente: GNOME/libadwaita desenham a própria moldura (CSD);
  // Qt e X11 aceitam a moldura do servidor. Troque para "server" para tentar forçar SSD.
  decorations: () => "auto",

  // Pedidos dos clientes (botões de CSD, F11…). Padrão do SDK: aceitar.
  onWindowRequest: () => "accept",

  permissions: {
    commands: ["launch", "session", "power", "screenshot"],
  },
});
