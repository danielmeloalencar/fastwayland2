# Testes de hardware

Adicione casos executáveis por Bash com extensão `.sh`. Eles são descobertos por `scripts/hw-test.sh`; veja `scripts/README.md` para o contrato e as regras de segurança.

- `m0-04-winit.sh`: spike aninhado, sem DRM/KMS, que abre `gnome-text-editor` e `kate` e exige mapeamento xdg-shell e transições reais de foco. Requer sessão gráfica e os dois aplicativos instalados; usa o barramento D-Bus da sessão existente para evitar a inicialização lenta de portais em um barramento isolado.
