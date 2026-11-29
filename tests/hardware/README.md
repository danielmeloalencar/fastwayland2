# Testes de hardware

Adicione casos executáveis por Bash com extensão `.sh`. Eles são descobertos por `scripts/hw-test.sh`; veja `scripts/README.md` para o contrato e as regras de segurança.

- `m0-04-winit.sh`: spike aninhado, sem DRM/KMS, que abre `gnome-text-editor` e `kate` e exige mapeamento xdg-shell e transições reais de foco. Requer sessão gráfica e os dois aplicativos instalados; usa o barramento D-Bus da sessão existente para evitar a inicialização lenta de portais em um barramento isolado.
- `m0-08-control-winit.sh`: regressão aninhada do socket Unix `0600`, do cliente real e do encerramento remoto; não é evidência de DRM ou libinput físico.
- `m0-08-drm-tty.sh`: spike DRM/KMS + libseat + libinput, somente com opt-in e proteções documentadas em `scripts/README.md`. Exige buffer do cliente confirmado após VBlank e testa saídas por atalho, SSH e watchdog com restauração do VT. Coleta diagnósticos paralelos de VT/logind/journal/DRM e aceita sondas de uma sessão por SSH (`--restore-probe`) ou atalho físico (`--local-shortcut`); `scripts/tests/m0_08_runner_test.py` exerce esse fluxo apenas com mocks, sem tocar hardware.
