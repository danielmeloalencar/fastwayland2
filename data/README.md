# Arquivos de sessão

- `fast-wayland.desktop` — entrada do display manager (GDM/SDDM/LightDM). O
  `Exec=fw run` entra no backend DRM/KMS; `fw doctor` verifica as dependências.
- `systemd/user/fast-wayland-session.target` — alvo da sessão gráfica. O
  `BindsTo=graphical-session.target` é necessário para que portais
  (`xdg-desktop-portal` ≥ 1.22) iniciem: começar de uma TTY não aciona o
  `graphical-session.target` por conta própria.

Instalação (quando o pacote existir, M7):
```
install -Dm644 data/fast-wayland.desktop /usr/share/xsessions/fast-wayland.desktop
install -Dm644 data/systemd/user/fast-wayland-session.target \
  "$XDG_CONFIG_HOME/systemd/user/fast-wayland-session.target"
systemctl --user enable fast-wayland-session.target
```
