# Scripts de verificação

Todos os caminhos são resolvidos a partir da raiz do repositório; os scripts podem ser chamados de qualquer diretório.

## `check.sh`
Verificação obrigatória e não interativa para desenvolvimento e CI. Valida o ROADMAP e a sincronia do STATUS sem regravar documentos, depois executa formatação, clippy, testes Rust, checagem dos tipos gerados (`generate_types --check`), typecheck e testes JS. Não executa testes de hardware nem de conformidade.

Para atualizar os tipos do IPC após mudar `crates/fw-ipc/src/messages.rs`, rode `cargo run -p fw-ipc --bin generate_types -- packages/core/src/generated/ipc.d.ts` e commite o arquivo resultante; se ele divergir do Rust, `scripts/check.sh` falha.

Se o STATUS estiver desatualizado, regenere-o explicitamente:

```sh
python3 scripts/status.py
scripts/check.sh
```

## `bootstrap-trixie.sh` e `fw doctor`
`bootstrap-trixie.sh --check` é o modo padrão e não altera o host: valida Debian 13, candidatos APT e as 20 dependências obrigatórias. `--install` é a única operação que instala pacotes, somente após ser explicitamente solicitada, usando root ou `sudo`.

```sh
scripts/bootstrap-trixie.sh --check
cargo run -p fw-cli -- doctor
cargo run -p fw-cli -- doctor --markdown > docs/adr/ADR-000-ambiente.md
```

`fw doctor` verifica ferramentas, pacotes, módulos pkg-config, protocolos e Smithay. Pacotes opcionais e um Smithay ainda não fixado geram avisos; ausência de requisitos gera saída 1. O modo Markdown inclui hardware, sessão, `apt-cache policy` e o inventário dos XMLs, sem instalar nada.

## `hw-test.sh`
Runner para testes de GPU, DRM/KMS, libinput, hotplug e sessão TTY. Os testes ficam em `tests/hardware/*.sh` e são executados em ordem lexical, cada um com timeout e log próprio.

```sh
scripts/hw-test.sh --list
scripts/hw-test.sh
FW_HW_TIMEOUT=20m scripts/hw-test.sh
```

Os binários podem ser substituídos por `FW_COMPOSITOR_BIN`, `FW_TESTCLIENT_BIN` e `FW_SHELL_HOST_BIN`; seus caminhos padrão ficam em `target/debug/`. Os casos M0-05, M0-06 e M0-07 usam os três no backend aninhado: validam, respectivamente, alpha/input, z-order/oclusão/hit-test e 120 transações de geometria com captura quadro a quadro. A M0-07 também faz uma segunda execução sem readback para medir a latência da transação separadamente. `m0-08-control-winit.sh` faz regressão do controle remoto e do socket `0600` sem alegar cobertura DRM. `m0-09-csd-ssd.sh` roda o spike CSD/SSD aninhado com gnome-text-editor, evince, kate e google-chrome: ativa a instrumentação com `FW_CSD_SPIKE=1`, injeta estados/ponteiro pelo socket de controle, grava logs `WAYLAND_DEBUG` por app e produz `matrix.md`/`result.txt` via `scripts/lib/m0_09_analyze.py`. Não toca DRM/VT; os comandos extras do socket são recusados sem a variável do spike. `m1-03-shell-host.sh` valida o host de produção: socket Wayland reservado ao shell, bundle local `fw://` com CSP e reinício automático após `kill -9` do host (mede o tempo até o novo `plano do shell privilegiado reconhecido`, exigindo <2 s e cliente sobrevivente). `FW_LEGACY_SHELL_APP_ID=1` mantém os spikes M0-05/06/07/10 funcionando com identificação por `app_id`; não é fronteira de segurança e não deve ser usado na sessão real. `m0-10-shell-compare.sh` compara a hipótese B (`fw-shell-host` WebKitGTK) com a A (`fw-wpe-spike`, WPE em processo): mede quadros, FPS, RSS da árvore e estabilidade por `FW_M0_10_SECONDS` (padrão `1800`, 30 min) e gera `comparison.md`/`result.txt` via `scripts/lib/m0_10_analyze.py`. A requer `WPE_BACKEND_LIBRARY=libWPEBackend-fdo-1.0.so`; o script exporta isso. A FFI do WPE fica em `fw-wpe-sys` (shim C + `// SAFETY:`), e o binário de medição em `fw-wpe-spike`.

### Cursor e cor de limpeza do compositor

`m1-11-cursor-nested.sh` é a regressão aninhada do **cursor desenhado pelo compositor** (defeito reportado no Gate G1): sobe o compositor sem shell e sem clientes, move o ponteiro pelo socket de controle e exige, nas capturas PPM, o sprite do tema XCursor encostado no ponto pedido e nada mais claro no quadro. Requer sessão gráfica hospedeira e tema em `/usr/share/icons/Adwaita/cursors`; fora disso retorna 77. Contrato dos dois interruptores: `FW_COMPOSITOR_DRAW_CURSOR=1` faz o backend winit desenhar o nosso ponteiro (no aninhado o hospedeiro já desenha o dele, e o cursor do hospedeiro não entra no framebuffer da janela — por isso a evidência precisa do nosso); no DRM o cursor é sempre desenhado, porque lá não existe cursor do sistema. `FW_DRM_CLEAR_COLOR=#rrggbb` define a cor com que o CRTC limpa o quadro; o padrão é escuro neutro — o verde claro usado desde a M1-08 era instrumentação ("o CRTC desenha") e num desktop é um defeito à vista, então `m0-08-drm-tty.sh` pede `FW_DRM_CLEAR_COLOR=1fbf1f` explicitamente onde o verde ainda é evidência visual.

### Sonda instrumentada M0-08 — ensaio completo SUSPENSO

**A sonda antiga `--restore-probe` passou, mas o ensaio completo continua bloqueado.** Após duas perdas de DRM master antes do watchdog e incidentes de mouse/teclado travados no GNOME, a sonda `target/m0-08-tty/20261129T011308Z-57454/` validou a restauração explícita de dois CRTCs, 3s de imagem, parada SSH sem watchdog, status `0`, retorno ao VT2 e entradas funcionais. Isso não explica a perda de master nem valida o watchdog. Agora o backend registra `errno`, cadeia de erros, estado DRM/libseat e `fgconsole` em falhas de render/page flip, e trata `PermissionDenied`/`DeviceInactive` como pausa temporária com retentativa, sem encerrar o loop. O runner coleta em paralelo `fgconsole`, `loginctl`, journal, `fuser` e `lsof` por ~12s. O watchdog só conta após o frame real do cliente e a configuração é rejeitada se ele puder se sobrepor à janela visível + SSH. **Nenhuma nova sessão real foi executada após essa instrumentação; só execute com opt-in explícito e supervisionamento.**

Sem outra máquina, use a sonda local:

```sh
scripts/test-m0-08-tty.sh --local-shortcut 2
```

Ela não usa SSH: ao ver a tela verde, pressione fisicamente `Super+Shift+E`. Isso atende à regra de segurança com atalho físico + watchdog; se você não pressionar, o watchdog encerra e restaura o VT de origem. O modo local ainda é uma sonda de **uma sessão**, não o aceite completo. A sonda `--restore-probe` continua disponível quando houver SSH para este mesmo host.

O launcher compila só os binários necessários, valida a restauração de VT antes de abrir DRM, aplica timeout e gera um pacote de feedback mesmo em falha. No modo `--restore-probe`, autentica e reutiliza SSH; no modo `--local-shortcut`, não usa SSH e exige o atalho físico. Ele usa modelo `mktemp` portátil, valida o limite do `ControlPath`, cria o socket de controle do compositor nesse mesmo diretório curto (caminhos acima de 107 bytes estouram `SUN_LEN` e impedem o DRM de abrir) e não roda fora de uma TTY física. A sonda exige frame do cliente correlacionado ao VBlank, saída confirmada (SSH ou atalho), snapshot antes do modeset, restauração explícita concluída sem `Failed to restore previous state` e sem o Drop atômico, liberação DRM/libseat e retorno ao VT de origem. O `fw-testclient` trata `EPIPE` no fechamento do compositor como saída normal, eliminando o ruído `Broken pipe` sem silenciar outras falhas. O runner agora captura as sessões GDM/greeter antes da sonda e observa 10s após o retorno ao VT (`FW_DRM_POST_OBSERVE_SECONDS`): se um greeter novo aparecer, a sonda falha em vez de escrever `result.txt`. Isso foi motivado por uma execução em que o GDM só apareceu alguns segundos depois do atalho. `FW_DRM_LIBSEAT_BACKEND=logind|seatd|builtin` força o backend da libseat (nunca use `auto`: não é nome válido e faz `Seat::open` falhar); sem a variável, o backend é auto-detectado. **Verificado em hardware neste host apenas com `logind`** (`LIBSEAT_BACKEND=logind`, `Seat opened with backend 'logind'` e `connect()` ao D-Bus no strace); `seatd`/`auto` não foram validados pelo M0-08 e não devem ser apresentados como caminho suportado. O strace ampliado (`ioctl,connect,openat`) é o padrão da sonda e grava `<caso>.strace` por sessão; `FW_DRM_STRACE=0` desliga. O `libseat_backend` do `build.log` mostra `unset` quando não há backend forçado.

Se ainda não houver SSH no host, prepare-o **antes**, no desktop, e valide o acesso:

```sh
sudo apt install openssh-server
sudo systemctl enable --now ssh
hostname -I
ssh usuario@IP-deste-computador true
```

Depois pressione `Ctrl+Alt+F3`, faça login, entre no repositório e execute:

```sh
scripts/test-m0-08-tty.sh --restore-probe usuario@IP-deste-computador 2
```

O segundo argumento posicional depois de `--restore-probe` é o VT do desktop de origem (padrão `2`). Sem o destino, o launcher pergunta e usa VT2. Antes de abrir DRM, ele solicita a autenticação SSH interativamente (senha e/ou confirmação da chave do host), abre um `ControlMaster` em diretório privado de caminho curto sob `/tmp/opencode` e reutiliza essa conexão nos comandos não interativos; o master e o diretório temporário são removidos na finalização, inclusive em falha. Aparecerá uma única tela verde por cerca de três segundos, encerrada automaticamente por SSH. Não pressione teclas, não use o mouse e não alterne VTs; o watchdog de dez segundos permanece como contingência. Aguarde a mensagem final e o retorno ao desktop.

Ao terminar, envie `target/m0-08-tty/latest.tar.gz`; o log principal fica em `target/m0-08-tty/latest/console.log` e o diagnóstico paralelo em `m0-08-drm-tty/restore-probe.diagnostics.log` ou `m0-08-drm-tty/local-shortcut.diagnostics.log`. `restore_probe=ok`/`local_shortcut_probe=ok` valida somente essa sonda e **não desbloqueia M0-08 nem o ensaio completo**. Em falha, não repita nem tente o modo completo: envie o pacote da mesma forma para diagnóstico.

O modo completo de três sessões exige **dupla confirmação** — `--full` **e** `FW_DRM_TTY_FULL=1` — e não dispara por acidente; o default continua sendo a sonda. Flags de modo conflitantes são rejeitadas. Exemplo:

```sh
FW_DRM_LIBSEAT_BACKEND=logind FW_DRM_TTY_FULL=1 \
  scripts/test-m0-08-tty.sh --full usuario@host 2
```

Para não decorar os comandos, existem dois scripts separados:

```sh
# host, via SSH same-host, ANTES da TTY:
scripts/m0-08-host-monitor.sh start
# ... ensaio na TTY ...
scripts/m0-08-host-monitor.sh stop

# TTY física (confirmação final "SIM"):
scripts/m0-08-full-tty.sh [usuario@IP] [VT-do-desktop]
```

`start` grava `target/m0-08-monitor/latest/journal.log` e `sampler.log`; o sampler root exige `sudo -n`. O script da TTY exige TTY real, `sshd` ativo, GNOME ativo no VT de restauração, strace e força `LIBSEAT_BACKEND=logind`.

A interface inferior do runner permanece documentada:

```sh
FW_DRM_TTY_TEST=1 FW_DRM_TTY_FULL=1 \
FW_DRM_SSH_TARGET=usuario@host \
FW_DRM_RESTORE_VT=2 \
scripts/hw-test.sh
```

O destino SSH precisa alcançar o mesmo host e checkout. O runner valida SSH e faz round-trip de VT antes de abrir DRM, exige um buffer do cliente confirmado no VBlank do mesmo frame ID, mantém watchdog independente e restaura o VT inclusive no timeout. Um SKIP ou a regressão winit não valida DRM/libinput físico.

**Segurança obrigatória:** antes de uma sessão TTY, mantenha acesso SSH de outra máquina ou o atalho `Super+Shift+E` e watchdog ativos. O runner não substitui essas proteções. Preferir compositor aninhado para testes que não exigem DRM.

**Gate G1 (M1-11) em DRM:** `tests/hardware/m1-11-g1-tty.sh` é o ensaio real do esqueleto vertical, com o mesmo padrão de opt-in. Pré-checagem sem DRM/VT: `tests/hardware/m1-11-g1-tty.sh --check`. Na TTY física (Ctrl+Alt+F3): `FW_G1_TTY_FULL=1 tests/hardware/m1-11-g1-tty.sh 2` (2 = VT do desktop a restaurar). Exige `SIM` digitado e anuncia as 4 fases (shell+apps, hotplug com contagem regressiva, crash do host, matriz); a linha `FINAL` marca o fim — antes dela o atalho de emergência corta a evidência. Sobe shell win11 + 4 apps reais, pede o hotplug físico do segundo monitor com janelas abertas (`FW_G1_HOTPLUG_TIMEOUT`, padrão 90 s), confere 2 CRTCs com nome real e 1 host por output (`FW_G1_REQUIRE_TWO_OUTPUTS=0` marca `not_available` em vez de falhar), mata um `fw-shell-host` medindo o restart (< 2 s) e a preservação das janelas dos clientes (`host_restart_ms`, `janelas_apos_crash`, `clientes_preservados`), conta os PPMs de `FW_COMPOSITOR_CAPTURE_SERIES` (`capturas_ppm` antes do crash, `capturas_ppm_total` e `capturas_durante_matriz` depois; o runner amplia a janela para `EVERY=150, MAX=260` ≈ 39000 redraws — com os padrões `every=6, max=200` ela fechava em ~48 s, ainda durante o hotplug, e nenhum arrasto era capturado; `captura_janela` registra o pedido) e roda a matriz nível 1 por classe (`matrix.txt` → `classes`, `matriz_drm`, `kill_fallback`). A espera do hotplug vigia o log a cada 5 s (regenerando o `plain` a cada volta) e encerra a fase no instante em que remoção+adição aparecem, dizendo o que já foi visto. O runner também mede a saúde dos destinos IPC no log já em estado final (`m1_11_tty.py ipc` → `ipc_conexoes`, `ipc_removidos`, `ipc_pendentes`, `ipc_send_falhas` → `ipc_limpo`): pendem de remoção só os hosts vivos e os avisos ficam na ordem das dezenas (a execução vazada deu 38.987). O PID do host é lido de `/proc` por `m1_11_tty.py host-pids` (o `pgrep -f` da primeira execução não encontrou host vivo e produziu um falso `not_tested`); antes do crash o runner confirma o IPC (`ipc_vivo`) e, se o compositor já caiu, marca `matriz_drm=not_tested` em vez de rodar drivers contra socket morto. A conversa inteira do runner, incluindo o stderr de cada classe (`matrix-<classe>.log`), fica na evidência (`runner-output.log`). Watchdog independente de `FW_G1_WATCHDOG_SECONDS` (padrão 600 s) encerra o compositor e restaura o VT; `Super+Shift+E` funciona o tempo todo. Desde a reabertura do gate o runner também marca `cursor=ok|partial|fail` (`m1_11_tty.py markers` → `cursor_loads`/`cursor_missing`): no DRM o ponteiro é desenhado pelo compositor, então nenhum ícone carregado é defeito e soma ao resultado. Evidência em `target/m1-11/g1-tty/<execução>/` com `result.txt` e `.tar.gz`. Fora do opt-in retorna 77 (SKIP); os marcadores são funções puras em `scripts/lib/m1_11_tty.py`, cobertas por `scripts/tests/m1_11_tty_runner_test.py` sem tocar hardware.

## `conformance.sh`
Runner para clientes de conformidade em `tests/conformance/*.sh`. Cada caso controla o compositor e os clientes necessários usando `FW_COMPOSITOR_BIN` e `FW_TESTCLIENT_BIN`. Assim como no hardware, há timeout e evidência por caso.

```sh
scripts/conformance.sh --list
scripts/conformance.sh
FW_CONFORMANCE_TIMEOUT=2m scripts/conformance.sh
```

A ausência de testes é informada e não finge cobertura. Para marcar um protocolo em `PROTOCOLS.md`, registre no JOURNAL/tarefa o diretório de logs produzido pelo caso correspondente.

## Contrato dos casos de teste
- Cada arquivo `.sh` é executado com Bash a partir da raiz do repositório.
- Retorno `0` significa sucesso; `77` registra **SKIP** por pré-requisito explícito ausente (sem alegar cobertura); qualquer outro código significa falha.
- `FW_SUITE_TEST_NAME` contém o nome do caso e `FW_SUITE_LOG_DIR`, o diretório da execução.
- O runner captura stdout/stderr em `<nome>.log` e o resultado em `<nome>.result` sob `target/`.
- Timeouts usam SIGTERM seguido de SIGKILL após 10 segundos e fazem a suíte falhar.
- Todos os casos são executados mesmo após uma falha; o resultado final agrega os erros.
