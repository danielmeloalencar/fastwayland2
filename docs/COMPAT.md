# COMPAT — matriz de compatibilidade de apps

Todo marco que mexe em janelas/input roda a matriz relevante. Marque: `✓` ok · `✗ #tarefa` falha · `–` não testado · `n/a`.

## Comportamentos (colunas)
Abrir/fechar · Mover pela barra (CSD/SSD) · Redimensionar (bordas/cantos) · Maximizar/Restaurar (botão + duplo clique) · Minimizar · Fullscreen (F11) · Menu de janela · Diálogo modal · Menus/popups/tooltips · Clipboard · DnD (arquivos/texto) · Arrastar aba para fora · HiDPI 1.25/1.5/2 · IME · Esquema escuro · Snap (layouts/assist) · Notificações · Tray · File chooser (portal) · Compartilhar tela · Layout de teclado · Áudio

## Apps de referência
| Classe | App (pacote Debian) | Decoração esperada | Status |
|---|---|---|---|
| GNOME/GTK4+libadwaita | gnome-text-editor, nautilus, gnome-calculator, gnome-control-center, gnome-system-monitor, loupe | CSD | M0-04: gnome-text-editor abrir/foco ✓; demais apps e comportamentos – |
| GTK3 | mousepad, evince/papers, gimp, inkscape | CSD/SSD | – |
| Qt6/Qt5 | kate, dolphin, vlc, qterminal, okular | SSD (xdg-decoration/KDE) ou CSD fallback | M0-04: kate abrir/foco ✓; demais apps e comportamentos – |
| Navegadores | firefox-esr, chromium | CSD (com opção SSD) | – |
| Office | libreoffice (gtk3 / qt6 / kf6) | SSD/CSD | – |
| Terminais/X11 | xterm, xeyes, xclock | X11 | – |
| Mídia/jogos | mpv, glxgears, vkcube (XWayland e nativo), Steam (XWayland) | n/a / fullscreen | – |
| Sandbox | apps Flatpak (security-context) | conforme app | – |

## Casos de borda obrigatórios
CSD com sombras grandes sobrepondo janela SSD · maximizar CSD (sombras somem via `tiled`/`maximized`) · snap em CSD · modal sobre pai maximizado · popup que ultrapassa o output · janela com `min/max size` fixos · mover janela maximizada · fullscreen com scanout direto · múltiplos monitores com escalas diferentes · hotplug com janelas abertas · crash do shell-host com janelas abertas.
