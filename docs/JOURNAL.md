# JOURNAL (append-only; mais recente no topo)

Template: `### AAAA-MM-DD · @agente · <ID>` → feito · descobertas · decisões · pendências · comandos úteis.

### 2026-11-29 · @opencode · done M0-08
- **Aceite real concluído** em `target/m0-08-tty/20261129T061827Z-19135/` com monitor root `target/m0-08-monitor/20261129T061740Z-17970/`: `result.txt` com `drm_tty=ok`, `session_stability=ok`, 3× `exit_status=0`, atalho/SSH/watchdog comprovados, backend logind, modesets sem erro, `vt_restore=ok origin=final method=logind_activate`, `vt_handoff=final_only`, sem greeter novo e sem SAK/sysrq no journal. Usuário confirmou desktop normal. `scripts/check.sh` verde; ROADMAP marcado `[x]`; STATUS regenerado.
- Causa raiz do bloqueio: SAK do console no atalho antigo `Ctrl+Alt+Shift+Esc` — `k_spec` processa `K_SAK` mesmo em `VC_OFF`, então `K_OFF` não resolve. Correção: `Super+Shift+E`. Backend **logind validado neste host**; `auto`/`seatd` não validados, documentados como não suportados por evidência. Teardown explícito (restaurar ativo → `pause()` → `drop()`), três sessões consecutivas sem VT2 intermediário e watchdog delegando `chvt` ao runner. Escopo: 1 dispositivo/conector/output; hotplug/multi-output ficam para M1. Push segue pendente de credenciais.

### 2026-11-29 · @usuario · M0-08
- Revisão aprovada e **GO autorizado** para uma única execução completa com `Super+Shift+E`: monitor root validado antes, `LIBSEAT_BACKEND=logind`, presença física e stop-conditions mantidas. Critério decisivo inclui `drm_tty=ok`, `session_stability=ok`, sem greeter novo e sem SAK no journal no instante do atalho. Usuário confirmou que a hipótese SysRq estava errada e aceitou o mecanismo `k_spec`/`K_SAK` em `VC_OFF`.

### 2026-11-29 · @opencode · M0-08
- Nova execução real `target/m0-08-tty/20261129T052319Z-17654/` com `target/m0-08-monitor/20261129T052305Z-17262/`: `kbd_mode_before=3` → `kbd_mode=off` → restauração `kbd_mode=3`, mas o journal tornou a registrar `Secure Attention Key sequence pressed on seat seat0` às `05:23:38.558685Z`, 136 µs antes do atalho do compositor às `05:23:38.558821Z`. A 1ª sessão saiu limpa (`exit_status=0`, KMS restaurado); a 2ª recebeu `Disable callback` e falhou por sessão libseat inativa. Não houve `result.txt` e o desktop travou. Portanto K_OFF **não** bloqueia este SAK.
- O código do console em `drivers/tty/vt/keyboard.c` explica o porquê: `k_spec()` ignora `VC_OFF` quando o símbolo é `K_SAK` ("SAK is allowed even in raw mode"). O atalho não é Alt+SysRq+K — `journalctl -k` não mostrou prefixo `sysrq:` neste boot, embora `kernel.sysrq=438` inclua o bit de SAK. A leitura de `dumpkeys` exige TTY/root e não foi feita daqui. Não há evidência para mexer em sysrq ou no keymap.
- Decisão do usuário: trocar o atalho de emergência para `Super+Shift+E`, como no projeto de referência (`Mod4+Shift+e=exit`). Implementado em `crates/fw-compositor/src/input.rs` (`logo && shift && KEY_E`), com testes, e propagado para launcher, runner, mocks e documentação. O helper `scripts/m0-08-kbdmode.py` foi removido: não resolve o SAK e deixaria o teclado sem tradução se o compositor morresse. Nenhum DRM/VT foi tocado pelo agente; diff ainda pendente de revisão e de autorização para nova execução.

### 2026-11-29 · @opencode · M0-08
- Tentativa de aplicar K_OFF falhou com `EINVAL (22)` em `KDSKBMODE`. O sudo e a leitura (`kbd_mode_before=3`) funcionaram; o erro era do helper ctypes, que passava o modo por ponteiro em vez de por valor. Corrigido o `ioctl` para passar `c_void_p(value)` no registro `arg`. Nenhum DRM/VT foi aberto nesta tentativa (launcher abortou antes do runner) e nenhuma nova execução foi feita pelo agente.

### 2026-11-29 · @opencode · M0-08
- Causa raiz finalmente identificada com o monitor root em `target/m0-08-tty/20261129T050900Z-28913/` + `target/m0-08-monitor/20261129T050750Z-27033/`: as três sessões terminaram com `exit_status=0`, restauração KMS OK e backend logind provado, mas no instante do atalho da 1ª sessão o journal registrou `Secure Attention Key sequence pressed on seat seat0` (`05:09:20.540060Z`) 134 µs antes do log do compositor (`05:09:20.540194Z`). O GDM nasceu ali (`c2`/`6`) e `session_stability=FAIL`. Não era perda de master: o console do kernel também recebia Ctrl+Alt+Shift+Esc e o logind interpretava como SAK.
- Correção preparada, sem hardware: `scripts/m0-08-kbdmode.py` lê/altera KDSKBMODE via ctypes/ioctl; o launcher aplica `K_OFF` no VT antes dos modos com atalho físico (`full`/`local-shortcut`) e restaura o modo original no `finalize`. Assim o kernel/logind não vê a combinação e o GDM não é disparado. Pré-voo do monitor root já validado pelo usuário (`monitor_validation=ok`). Nenhuma nova execução foi autorizada ainda.

### 2026-11-29 · @opencode · M0-08
- Reestruturação preparada para revisão, sem hardware: removidos `restore_vt between_*` e os `sleep 3` entre sessões — as três sessões agora são consecutivas no VT de teste, sem estressar o handoff VT2→VT3 com o mutter. A restauração final tenta `loginctl activate <sessão-do-VT2>` (SwitchTo coordenado) antes do `chvt`, com fallback. Marcadores `vt_handoff=final_only` e `method=` registrados; testes mock atualizados para exigir ausência de `origin=between_*`. Nenhuma execução real foi autorizada.

### 2026-11-29 · @opencode · M0-08
- Repetição do ensaio completo `target/m0-08-tty/20261129T044706Z-190762/`: **stop-conditions atingidas**. 1ª sessão passou (atalho, `exit_status=0`, restauração OK) e o VT2 foi restaurado. A 2ª sessão levou ~8s para iniciar o EGL, recebeu `Disable callback` da libseat e, no primeiro quadro, o `MODE_ATOMIC` falhou com `Permission denied (os error 13)` (`New screen configuration invalid!`); o compositor saiu com erro, a restauração do CRTC também falhou com `EPERM` e o runner abortou antes da terceira sessão. O usuário confirmou que, ao voltar ao desktop, o input ficou lento/travou. Isso é a recorrência do mecanismo (b): master/modeset revogado entre sessões, agora com logind forçado e backend provado por `connect()` ao D-Bus.
- O monitor do host `target/m0-08-monitor/20261129T044654Z-190412/` não produziu journal/sampler úteis: os arquivos só contêm `sudo: uma senha é necessária`. Corrigido o script para exigir `sudo -v` interativo e falhar antes de iniciar, em vez de gerar evidência vazia. Nenhuma nova execução em hardware foi feita pelo agente; M0-08 permanece bloqueada e não deve ser repetida até que a causa externa da revogação seja identificada.

### 2026-11-29 · @opencode · M0-08
- Ensaio completo real `target/m0-08-tty/20261129T043916Z-165160/`: as três sessões chegaram ao comportamento esperado — atalho, SSH e watchdog com `exit_status=0` nas duas primeiras, watchdog disparado após 10s, parada pelo socket e restauração KMS sem erro (`MODE_SETCRTC`/`MODE_ATOMIC` com retorno 0, 1 `SET_MASTER/EACCES` inicial esperado por sessão, 0 `DROP_MASTER`, backend logind provado por `connect()` ao D-Bus). O usuário viu a tela verde e o retorno automático ao desktop.
- Falha de evidência apenas na terceira sessão: o watchdog roda em `setsid` sem terminal de controle e `chvt` dele falhou com `EACCES` em `/dev/tty0`; o cleanup do runner restaurou VT2 (`vt_restore=ok origin=cleanup`) e o desktop ficou normal. O runner não escreveu `result.txt` porque exigia `watchdog_restore_vt=ok`. Corrigido: watchdog agora delega o `chvt` ao runner (que tem a TTY) e o aceite exige `watchdog_restore_vt=delegated_to_runner` + `vt_restore=ok origin=final`. O monitor do host também passou a pedir `sudo -v` no início para o sampler root não falhar em background.
- Diagnósticos capturaram sessões GDM/greeter durante a janela, mas `session_stability` não chegou a ser avaliado porque o runner saiu antes; não se afirma que não houve greeter novo. Nenhuma nova execução foi feita pelo agente.

### 2026-11-29 · @opencode · M0-08
- Criados dois scripts separados para reduzir erro operacional: `scripts/m0-08-host-monitor.sh start|stop` (host via SSH: journal do logind/gdm + sampler de VT/clients/sessões) e `scripts/m0-08-full-tty.sh` (TTY física: pré-voo, confirmação `SIM`, backend logind forçado e chamada do modo completo). Nenhum foi executado em hardware pelo agente.

### 2026-11-29 · @opencode · M0-08
- Gate explícito do ensaio completo implementado, pendente de revisão do usuário antes de qualquer execução: launcher exige `--full` **e** `FW_DRM_TTY_FULL=1`; runner rejeita modos conflitantes e continua com default de sonda. `FW_DRM_LIBSEAT_LOG_LEVEL` pode ser repassado se a linha C da libseat for desejada. Strace ampliado já é padrão. Simulações mock cobrem a dupla confirmação. Nenhum hardware foi tocado.

### 2026-11-29 · @opencode · M0-08
- Decisão registrada: aceita a prova do backend logind por `LIBSEAT_BACKEND` forçado + abertura de seat bem-sucedida (sem fallback na libseat), sem sonda dedicada para `connect()`. Corrigido um bug real encontrado na revisão: o runner exportava `LIBSEAT_BACKEND=auto` quando nada era forçado; `auto` não é nome de backend e faria `Seat::open` falhar no caminho default. Agora a variável só é repassada quando definida, e valores inválidos são rejeitados no launcher.
- Strace ampliado (`ioctl,connect,openat`) virou padrão, com `FW_DRM_STRACE=0` como opt-out; `strace` entrou na checagem de dependências. Nenhuma execução em hardware foi feita, e o ensaio completo de três sessões continua sem autorização.

### 2026-11-29 · @opencode · M0-08
- Sonda `target/m0-08-tty/20261129T034636Z-83645/` com `FW_DRM_LIBSEAT_BACKEND=logind`: **funcionalmente passou** — `exit_status=0`, restauração KMS sem `EACCES` de modeset, 1 `SET_MASTER/EACCES` inicial, 0 `DROP_MASTER`, 2 `MODE_SETCRTC` e 193 `MODE_ATOMIC` com retorno `0`, sem GDM. O runner marcou `FAIL` apenas porque exigiu a linha `Seat opened with backend 'logind'`, que o Smithay 0.7.0 não emite e a libseat C não loga no nível padrão.
- O env forçado chegou ao compositor (`libseat_backend="logind"` no log dele) e `Seat::open` prosperou — com `LIBSEAT_BACKEND=logind` não há fallback, logo o seat foi aberto pelo logind. Ainda assim, para prova direta, o strace foi ampliado para `ioctl,connect,openat`: uma próxima execução poderá correlacionar `connect()` a `/run/dbus/system_bus_socket` (logind) ou `/run/seatd.sock` (seatd). A checagem do runner agora aceita log, connect ou ambiente forçado com abertura bem-sucedida; nenhuma nova execução em hardware foi feita pelo agente.

### 2026-11-29 · @opencode · M0-08
- Autorizada uma única sonda SSH com `FW_DRM_LIBSEAT_BACKEND=logind` para eliminar a ambiguidade do backend. `LIBSEAT_BACKEND` agora é passado explicitamente ao `setsid env ... "$BIN"`, `RUST_LOG` inclui `libseat=info`, e o runner falha a sonda se a linha `Seat opened with backend 'logind'` não aparecer. `FW_DRM_STRACE=1` continua. Nenhum hardware foi executado pelo agente; ensaio completo segue sem autorização.

### 2026-11-29 · @opencode · M0-08
- Sonda SSH instrumentada `target/m0-08-tty/20261129T033321Z-63068/` **passou**: `restore_probe=ok`, `exit_status=0`, cliente/VBlank correlacionados, 3s visíveis, parada por SSH sem watchdog, restauração explícita sem `EACCES` de modeset, VT2 restaurado, `session_stability=ok` após 10s e o usuário confirmou que o desktop permaneceu normal (sem GDM, sem lentidão/travamento de input).
- `strace` confirma a separação dos dois `EPERM`: há exatamente **1** `DRM_IOCTL_SET_MASTER` com `EACCES` na abertura (`DrmDeviceFd::new` → `privileged=false`, esperado) e **0** `DROP_MASTER`; todos os `MODE_SETCRTC` (2) e `MODE_ATOMIC` (193) retornaram `0`. Isso valida a correção de teardown `restore(ativo) → pause() → drop(surface)`.
- Backend da libseat continua **ambíguo**: `LIBSEAT_BACKEND=auto`, `/run/seatd.sock` existe e a linha `Seat opened with backend '...'` não apareceu no log capturado. O journal de `systemd-logind` e o debugfs `dri/*/clients` ficaram restritos ao usuário. Não houve nova execução com backend forçado nem ensaio completo; M0-08 permanece bloqueada no aceite das três saídas.

### 2026-11-29 · @opencode · M0-08
- Revisão confirmou que `device.pause()` já é incondicional no teardown (`restore` → `pause` → `drop(surface)` → `return result`), sem o gating antigo em `result.is_ok()`. Também confirmou que os opt-ins chegam ao compositor: launcher repassa `LIBSEAT_BACKEND`/`FW_DRM_STRACE` ao runner, e o runner usa `setsid env ... [strace ...] "$BIN"`. Com `strace`, `CURRENT_PID` continua sendo o líder do grupo (strace/setsid), então watchdog e cleanup usam o grupo correto.
- Preparação extra para a sonda SSH autorizada: `build.log` registra `strace` e `libseat_backend`, `progress.txt` registra o wrapper, e o diagnóstico amostra `/sys/kernel/debug/dri/*/clients` e o journal de `systemd-logind` (quando o usuário tiver acesso). Autorizada uma execução `--restore-probe` com `FW_DRM_STRACE=1`; ensaio completo de três sessões segue bloqueado. Nenhum hardware foi tocado pelo agente.

### 2026-11-29 · @opencode · M0-08
- Análise recebida separou dois `EPERM`: (a) `SET/DROP_MASTER` falha por design quando o fd vem via libseat/logind/seatd — o daemon é o dono do master; (b) `clear_state`/`set_crtc`/page flip falham quando o fd deixa de ser master corrente. O `acquire_master_lock()` explícito no shutdown era falso caminho e foi removido; o `DrmDeviceFd::new` continua decidindo `privileged` e o Smithay não tenta master nesse modo.
- Teardown invertido: restaurar o KMS ainda com o dispositivo ativo, depois `device.pause()` e só então `drop(surface)`. Isso evita que o `Drop` da superfície rode `clear_state` (segundo modeset) por cima da restauração, mesmo quando ela falha. Nenhuma pré-condição fatal de master voltou ao init.
- Runner: watchdog só faz `chvt` depois de confirmar que o compositor saiu; diagnóstico passou a amostrar `seatd`/`systemd-logind`, `/run/seatd.sock` e `LIBSEAT_BACKEND`, e `RUST_LOG` inclui `smithay::backend::session=debug`. `FW_DRM_STRACE=1` e `FW_DRM_LIBSEAT_BACKEND=<logind|seatd>` são opcionais e nunca ligados por padrão, pois mudam o comportamento.
- Não forcei `LIBSEAT_BACKEND`, não mudei `DrmDevice::new(fd, true)` e não implementei `K_OFF`: cada um pode alterar o console/handoff e não há evidência suficiente para aplicá-los às cegas. Verificação sem hardware: Rust/clippy e simulações verdes; nenhuma nova execução TTY/DRM foi feita.

### 2026-11-29 · @opencode · M0-08
- Terceira sonda local real (`target/m0-08-tty/20261129T024452Z-7773/`): mesma sequência de falha da anterior. Tela verde/VBlank/atalho funcionaram (frame 145); no shutdown, `device_active=true`, `session_active=true`, mas `acquire_master_lock()` e depois `clear_state`/`set_crtc` receberam `errno=13 PermissionDenied`, sem `PauseSession`. Novamente apareceu sessão GDM/greeter no diagnóstico, o usuário fez login e relatou input ficando lento e depois travando de vez. Não houve `result.txt`; o runner saiu no caminho de falha antes da observação pós-saída escrever o resumo. M0-08 permanece bloqueada e nenhuma nova execução foi feita pelo agente.
- Estado para handoff: a hipótese de perda transitória tratada com pausa no runtime não se aplica ao teardown — o compositor termina com status 1 ao não conseguir devolver o KMS. `LIBSEAT_BACKEND=auto` ainda não foi provado em runtime; `fgconsole` falha dentro do compositor. Entradas do GNOME voltaram a travar após o GDM, diferente da sonda anterior em que estavam fluidas. Próximo passo exige revisão mais profunda de master/libseat/VT e do handoff GNOME, sem repetir hardware às cegas.

### 2026-11-29 · @opencode · M0-08
- Sonda local real `target/m0-08-tty/20261129T023307Z-172337/`: **efeito visual e atalho funcionaram** — cliente/VBlank correlacionados, 3s de tela verde, `Ctrl+Alt+Shift+Esc` recebido no frame 202, sem watchdog e sem SSH. O aceite **falhou**: `exit_status=1` porque `clear_state` e a restauração explícita receberam `Permission denied (os error 13)` 0,53s após o atalho; não há `PauseSession` no log. O diagnóstico paralelo mostrou sessão GDM/greeter nova ~8s depois do retorno ao VT2 e a sessão 2 como `Active=no`; o usuário confirmou a ida ao login. Diferente das tentativas anteriores, **não houve lentidão extrema de teclado/mouse** — entrada permaneceu fluida.
- Correção preparada, sem novo hardware: o shutdown agora tenta `acquire_master_lock()` de forma não fatal antes de derrubar a superfície/restaurar, com errno/VT instrumentados (sem reintroduzir a pré-condição fatal de init). O runner passou a observar 10s após a saída e falha se aparecer uma sessão GDM/greeter nova, em vez de escrever `result.txt` cedo. Simulações cobrem isso e `scripts/check.sh` está verde; nova sonda exige opt-in explícito.

### 2026-11-29 · @opencode · M0-08
- Primeira sonda local real (`target/m0-08-tty/20261129T022743Z-144700/`) **não chegou ao DRM**: o usuário não viu tela verde. O log mostra `vt_roundtrip=ok`, depois `Error: Error { kind: InvalidInput, message: "path must be shorter than SUN_LEN" }`; não houve cliente, modeset, VBlank nem disparo do watchdog, e o cleanup restaurou VT2. Causa: o socket de controle `$EVIDENCE/local-shortcut.sock` tinha 109 bytes, acima do limite de 108 incluindo NUL; a sonda SSH antiga com `restore-probe.sock` tinha exatamente 107 e passou.
- Correção sem nova execução em hardware: launcher e runner agora usam um diretório curto sob `/tmp/opencode` para o socket do compositor (o mesmo usado pelo `ControlPath` SSH), validam o comprimento máximo e registram `control_dir` no `environment.txt`. O modo local não precisa mais depender do nome longo dentro do diretório de evidências. Simulações dos dois modos e `scripts/check.sh` passaram; nenhuma repetição foi autorizada automaticamente.

### 2026-11-29 · @opencode · M0-08
- O usuário autorizou uma nova sonda real, mas informou que não há outra máquina para SSH. A sonda SSH anterior foi mantida, e foi acrescentado o modo `--local-shortcut`: uma sessão, sem SSH, encerrada por `Ctrl+Alt+Shift+Esc` físico, com o watchdog independente como contingência e restauração do VT. Isso satisfaz a regra "SSH de outra máquina **ou** atalho + watchdog" sem fingir que o aceite completo foi liberado.
- Nenhuma execução em hardware foi feita pelo agente. O launcher agora recusa `--local-shortcut` fora de TTY física antes de build/DRM, e o runner registra `local_shortcut_probe=ok` somente com atalho, frame/VBlank, restauração KMS e retorno de VT. Simulações locais cobrem o modo local, o modo SSH, as três saídas, a recusa do completo e a sobreposição watchdog/visível; nenhuma tocou DRM/VT.

### 2026-11-29 · @opencode · M0-08
- Instrumentação preparada, sem nova sessão TTY/DRM: todo erro de page flip, render, callback, evento do dispositivo e captura KMS agora registra `errno`, cadeia de causas, `device.is_active()`, `session.is_active()`, `fgconsole`, `LIBSEAT_BACKEND` e se a falha foi classificada como transitória. `PermissionDenied`/`DeviceInactive` seguem o padrão do anvil: pausa com suspensão de libinput/DRM e retentativa pelo event loop, sem `loop_signal.stop()`. Erros de contexto/cliente continuam fatais.
- Consultados o anvil do Smithay `v0.7.0` (`frame_finish`: `DeviceInactive` não reagenda, `PermissionDenied` reagenda; `render_surface`: ambos reagem) e `viewport-use-como-referencia/crates/viewport/src/udev.rs` (`PauseSession` suspende libinput; `ActivateSession` retoma). Nenhum código GPL foi copiado; o pin `=0.7.0` continua.
- O runner passou a coletar em paralelo, por ~12 s, `fgconsole`, `loginctl show-session`, journal filtrado, `fuser /dev/dri/card0` e `lsof` do compositor. O watchdog agora arma o cronômetro após o primeiro frame real do cliente e o runner rejeita configurações em que ele se sobrepõe à janela visível + parada SSH. O launcher usa modelo `mktemp` portátil, valida o comprimento do `ControlPath` e mantém o diretório curto. O `fw-testclient` trata `EPIPE` ao fechar o compositor como saída normal, eliminando o ruído pós-encerramento sem esconder outros erros.
- Verificação sem hardware: 6 testes Python do runner (4 novos), 7 testes Rust e `scripts/check.sh` verdes, incluindo simulações das três saídas, da sonda, da recusa do modo completo e da rejeição da sobreposição watchdog/visível. Não houve DRM, VT, logind ou libinput reais alterados nesta rodada. A causa da perda de master aos ~6 s e o backend efetivo da libseat continuam sem comprovação em hardware; nova sonda diagnóstica exige opt-in explícito do usuário.

### 2026-11-29 · @kimi · M0-08
- Terceira sonda real (`target/m0-08-tty/20261129T011308Z-57454/`) **passou**: o usuário viu o verde por 3s, voltou ao GNOME e confirmou mouse/teclado funcionais. O cliente apresentou 187 quadros no VBlank; a parada foi por SSH sem watchdog, com status `0`. Os CRTCs 72 e 91 e seus framebuffers/conectores foram restaurados explicitamente, sem `EINVAL` nem Drop atômico, e VT2 foi confirmado. `result.txt` contém `restore_probe=ok`.
- O `Broken pipe` posterior ao marcador de encerramento ocorre no log compartilhado ao fechar a conexão e não alterou o status; fica registrado sem superinterpretação. A evidência cobre apenas a sonda SSH de uma sessão. A perda anterior de master na terceira sessão e o disparo real do watchdog continuam pendentes; M0-08 e o modo completo permanecem bloqueados. Nenhum novo ensaio foi executado pelo agente.

### 2026-11-29 · @kimi · M0-08
- Segunda sonda real (`target/m0-08-tty/20261129T003913Z-50265/`) abortou antes de cliente/modeset: o ioctl cru `acquire_master_lock()` recebeu `EPERM`. Não houve verde nem `result.txt`; VT2 foi restaurado e a restauração por `set_crtc` não foi exercitada.
- A revisão externa do commit `380a5cb` estava correta sobre a contradição do runner commitado (marcador do Drop versus `pause()`), mas essa correção já existia no working tree executado e não explica a nova falha. `/tmp/opencode` funcionou; autenticação e preflight passaram.
- A referência `crates/viewport/src/udev.rs` e o comentário de `DrmDeviceFd::new` no upstream 0.7 mostram que o ioctl inicial não deve ser pré-condição fatal: kernels novos concedem master automaticamente no primeiro modeset. A verificação fatal foi removida; frame/VBlank continua obrigatório. Nenhuma nova sonda real foi executada.

### 2026-11-28 · @kimi · M0-08
- Primeira sonda real (`target/m0-08-tty/20261128T232820Z-36453/`) **falhou**: cliente/VBlank e parada SSH sem watchdog passaram, mas o Drop do Smithay tentou restaurar KMS e recebeu `EINVAL`. Não há `result.txt`; status `0` do compositor não significa sucesso da sonda. O VT2 retornou e o usuário não relatou novo travamento, mas viu o GNOME reaparecer primeiro no HDMI e depois no DisplayPort primário.
- O verde não foi percebido porque a parada ocorreu cerca de 39 ms após o primeiro callback do cliente (87 ms após o primeiro VBlank). A próxima sonda precisará manter a imagem por alguns segundos. O aviso inicial de DRM master continua sob diagnóstico; page flips posteriores funcionaram e não se infere causalidade para o erro de saída.
- A causa estrutural do `EINVAL` é o Drop upstream 0.7 devolver propriedades legadas/imutáveis e framebuffer objects num commit atômico indivisível. A referência resolve isso no fork `atomic-exit-restore`; o pin `=0.7.0` foi mantido. Implementados master explícito e snapshot/restauração mínimos de CRTC/modo/framebuffer/conectores, com `pause()` somente depois de sucesso e erro de processo em falha. Compilação, clippy, testes, regressão winit e simulações passaram; nenhuma nova sonda real foi executada e a correção ainda não tem evidência de hardware.

### 2026-11-28 · @kimi · M0-08
- Preparada a sonda `scripts/test-m0-08-tty.sh --restore-probe <destino> 2`: uma única sessão, parada automática por SSH, sem atalho físico e sem a terceira sessão que perdeu master. O runner exige frame/VBlank, parada SSH sem watchdog, tentativa de restauração KMS sem erro e retorno ao VT; `restore_probe=ok` não conclui M0-08.
- O modo completo continua recusado no launcher e no runner. Sintaxe, recusa do modo completo, recusa fora de TTY, simulação da sonda e simulação das três sessões passaram. Nenhuma sonda real foi executada pelo agente; o próximo passo é o usuário rodar somente a sonda e devolver `target/m0-08-tty/latest.tar.gz`.

### 2026-11-28 · @kimi · M0-08
- Sétima tentativa em `target/m0-08-tty/20261128T194024Z-2843/`: atalho e SSH passaram; a terceira sessão apresentou o cliente, mas perdeu DRM master aos ~6,4s (`Permission denied`), antes do watchdog de 10s. Sem `PauseSession` anterior no log, sem relato de troca manual e sem `result.txt`; a transição ao GDM e o travamento posterior de inputs continuam sem causa conclusiva.
- Causa de shutdown encontrada na referência e no Smithay 0.7: nosso `device.pause()` tornava o dispositivo inativo e impedia `Drop for AtomicDrmDevice` de tentar restaurar o estado KMS anterior. O notifier também sobrevivia no event loop além do marcador de liberação. Removido o `pause()` da saída normal e o event loop agora é derrubado explicitamente antes do marcador final.
- Limite da correção: o upstream 0.7 ainda pode falhar com `EINVAL` ao restaurar; o runner agora exige a marca de tentativa e rejeita `Failed to restore previous state`. Não houve ensaio real e não se afirma que a perda de master ou os inputs do GNOME estejam resolvidos. Smithay `=0.7.0` permanece pinado, sem fork nem código GPL copiado.
- Launcher e runner real agora recusam execução antes de DRM/troca de VT. Recusas e simulação mock das três sessões passaram; M0-08 continua `[!]` e nenhum novo ensaio TTY deve ser solicitado neste estado.

### 2026-11-28 · @kimi · M0-08
- Correção documental: `viewport-use-como-referencia/` não está mais praticamente vazio; o checkout contém código-fonte Rust/JS, manifests, scripts e documentação. As seções históricas de M0-01 a M0-07 foram marcadas como desatualizadas, sem reescrever as evidências originais das tarefas.
- Referência DRM consultada em `crates/viewport/src/udev.rs`, `main.rs`, `state/shell_lifecycle.rs`, `scripts/restore-proof.sh` e `docs/RUST-REWRITE.md`: libinput é suspenso/retomado com a sessão e o estado KMS anterior é restaurado explicitamente no teardown, em vez de depender apenas de `Drop`.
- Limite: a restauração explícita usa o fork Smithay `atomic-exit-restore`; nosso Smithay `=0.7.0` continua pinado e nenhum código GPL foi copiado. A consulta fornece hipóteses de diagnóstico, não evidência de correção do incidente no GNOME nem libera novos ensaios TTY.

### 2026-11-28 · @kimi · M0-08
- Sexta tentativa: `target/m0-08-tty/20261128T192322Z-12005/`. Atalho, SSH e restaurações intermediárias passaram. Na terceira sessão, o usuário trocou de VT após ~7s ao ver os monitores apagados; o page flip perdeu DRM master (`Permission denied`) e o compositor saiu antes do watchdog de 45s. O `grep` final falhou sem mensagem e não houve `result.txt`.
- O usuário relatou inputs travados no GDM e lag posterior na sessão principal. Depois do retorno VT3→VT2, não há processo do ensaio retendo DRM/input, a carga está baixa e não surgiram novos erros do GNOME; a causa do lag permanece indeterminada. Não repetir hardware até a sessão estar normal.
- Watchdog padrão do ensaio reduzido para 10s, instrução da terceira fase movida para antes do KMS e verificações finais agora diagnosticam saída antecipada ou ausência das marcas do watchdog. Simulação completa e `scripts/check.sh` verdes; M0-08 continua `[!]`.

### 2026-11-28 · @kimi · M0-08
- Quinta tentativa: `target/m0-08-tty/20261128T184013Z-761783/`. Atalho físico e parada por SSH passaram com cliente real correlacionado ao VBlank e saídas `0`; o watchdog não foi alcançado porque a checagem fixa de 0,5s falhou ao reativar VT3 para a terceira sessão. O cleanup restaurou VT2.
- Incidente de segurança: o usuário viu tela preta, retornou ao login do GNOME e relatou bloqueio temporário de mouse/teclado após entrar. Não restaram processos do ensaio retendo dispositivos de entrada e o journal não forneceu causa conclusiva. Não se afirma causalidade nem segurança validada.
- Runner corrigido: `activate_vt` confirma `fgconsole` por até 10s; o VT de origem é restaurado por 3s entre as sessões; instruções proíbem interação nesses retornos. Simulação ANSI completa passou, incluindo as duas restaurações intermediárias. M0-08 continua `[!]` até watchdog real e ausência de recorrência do problema de entrada.

### 2026-11-28 · @kimi · M0-08
- Quarta tentativa: `target/m0-08-tty/20261128T182348Z-759269/`. A tela verde foi o cliente Wayland real, mapeado e confirmado após o callback do VBlank 4. Foram registrados 1.180 VBlanks e 1.177 callbacks de janela; o cleanup restaurou VT2. A sessão desenha, mas o aceite ainda não passou nos encerramentos.
- Falha de evidência do runner: os códigos ANSI do `tracing` ficam entre `frame` e `=`, portanto `frame=[0-9]+` não casava e `wait_ready` expirou apesar dos eventos corretos. O parser agora remove ANSI, reconhece o log real e rejeita frames divergentes. A instrução do atalho passou a aparecer antes do KMS: tela verde → aguardar 2s → `Ctrl+Alt+Shift+Esc`.
- Simulação das três sessões novamente verde e `scripts/check.sh` verde. M0-08 permanece `[!]` até uma execução real comprovar atalho, SSH sem watchdog e disparo/restauração do watchdog.

### 2026-11-28 · @kimi · M0-08
- Terceira tentativa: `target/m0-08-tty/20261128T181216Z-757293/`. Autenticação/master SSH e VT3→VT2→VT3 passaram. DRM abriu NVIDIA RTX 3060 em `/dev/dri/card0`, HDMI-A-1 1920×1080@60, EGL/GLES e libinput; dois quadros KMS foram submetidos e concluídos por VBlank. O retorno automático a VT2 foi o cleanup após falha do runner, não uma saída válida do ensaio.
- Falha de orquestração: `wait_ready` e `wait_exit` usavam `name` na mesma declaração `local` que o criava, disparando `variável não associada` com `set -u`. Corrigidas as duas atribuições. A simulação também revelou que `>` do compositor podia sobrescrever marcas `>>` do watchdog no mesmo log; ambos agora usam append após truncamento único.
- Runner completo simulado sem hardware: três sessões, frame/VBlank correlacionado, atalho, SSH sem watchdog, disparo/restauração do watchdog e saídas `0` passaram. `scripts/check.sh` verde. O aceite continua `[!]`: a evidência real ainda não inclui cliente confirmado nem os três encerramentos.

### 2026-11-28 · @kimi · M0-08
- Segunda tentativa do launcher: `target/m0-08-tty/20261128T180709Z-755613/`. A autenticação interativa não chegou a ocorrer: o OpenSSH acrescentou 16 caracteres ao `ControlPath` e rejeitou o socket com 109 bytes (`unix_listener: ... too long for Unix domain socket`), acima do limite de 108 incluindo NUL. Nenhum DRM foi aberto e nenhum VT foi trocado.
- Correção: `mktemp -d /tmp/opencode/fw-m0-08.XXXXXXXX` com socket `s`, permissão `0700` e remoção na finalização. O caminho de exemplo com o sufixo interno mede 50 bytes. Sintaxe, `--help`, recusa fora de TTY e `scripts/check.sh` verificados; o aceite continua `[!]` até uma nova execução real completa.

### 2026-11-28 · @kimi · M0-08
- Primeira tentativa do launcher em TTY: `target/m0-08-tty/20261128T175423Z-753367/`. O host `daniel@192.168.1.8` respondeu, mas o preflight não interativo falhou com `Permission denied (publickey,password)`. O pacote contém apenas build e console; nenhum DRM foi aberto e nenhum VT foi trocado, portanto a tentativa não é evidência do backend.
- Correção do launcher: autenticação SSH inicial interativa, conexão `ControlMaster` persistente em diretório `0700`, reutilização via `FW_DRM_SSH_CONTROL_PATH` e encerramento do master na finalização. O runner recusa um socket de controle inexistente e registra no preflight se reutilizou a conexão.
- A tarefa continua `[!]`: é necessário repetir o launcher, concluir a autenticação e obter as três sessões reais com atalho, SSH e watchdog. Sintaxe, `--help`, recusa fora de TTY e `scripts/check.sh` verificados; nenhuma cobertura de hardware foi presumida.

### 2026-11-28 · @kimi · M0-08
- Implementação: backend `winit|drm` com udev, libseat, libinput, GBM/GLES/KMS e VBlank; winit continua padrão. `Ctrl+Alt+Shift+Esc` é interceptado antes do cliente, socket Unix `0600` aceita `stop`, sinais fazem saída ordenada e os recursos DRM/EGL são liberados antes do fechamento da libseat. `unsafe` EGL ficou isolado em `fw-drm-sys`.
- Segurança do ensaio: runner com opt-in, preflight SSH, round-trip de VT antes de abrir DRM, watchdog externo e restauração do VT. Três sessões previstas comprovam separadamente atalho, SSH e disparo do watchdog; o frame callback é correlacionado ao ID do quadro concluído no VBlank.
- Verificação real sem TTY: `target/hw-test/20261128T174011Z-748339/` registra **5 PASS e 1 SKIP**; regressões M0-04 a M0-07 e controle winit verdes. `scripts/check.sh`, clippy, testes, build e SIGTERM ordenado verdes. O SKIP não é cobertura DRM.
- **Bloqueio:** não há `sshd`/`dropbear` ativo nem alvo SSH disponível; a sessão GNOME ocupa VT2 e nenhum ensaio TTY foi executado. Sintoma impeditivo é a ausência das saídas de emergência exigidas, não uma falha observada do backend. A tarefa permanece `[!]`, sem marcar o aceite de sessão/desenho/saídas em hardware.
- Desbloqueio: com SSH ao host e TTY física livre, rodar `FW_DRM_TTY_TEST=1 FW_DRM_SSH_TARGET=<destino> FW_DRM_RESTORE_VT=<VT-do-desktop> scripts/hw-test.sh`. Nenhum pacote foi instalado e nenhuma cobertura de hotplug/multi-output foi presumida.

### 2026-11-28 · @kimi · M0-07
- Feito: IPC Unix seqpacket para `setGeometry`/`ack`, fila transacional no compositor e no core/mock, cena WebKit de 120 movimentos e captura quadro a quadro. A geometria só é aplicada no commit da raiz do shell após o ack, e o shell retorna ao topo depois do movimento.
- Evidência real: `target/hw-test/20261128T153115Z-727258/`; **187 quadros e 120 transações sem desalinhamento**, com ordem e aplicação única verificadas por logs. Regressões M0-04/M0-05/M0-06 verdes no mesmo runner; `scripts/check.sh` verde.
- Latência sem readback: request→commit mediana 36,651 ms, p95 66,403 ms; ack→commit mediana 20,625 ms, p95 33,167 ms. A captura por `glReadPixels` foi medida separadamente para não inflar o resultado da transação.
- Decisão: ADR-003 mantém a transação request→ack→commit como rascunho validado. O socket `0600` e `app_id` são instrumentação do spike, não a fronteira privilegiada final; integração produtiva fica para M1-02/M1-05.
- Limites: backend aninhado, uma janela/output e escala 1; sem alegação de DRM/KMS, scanout, múltiplos outputs, eventos físicos/libinput ou arrastos concorrentes.

### 2026-11-28 · @kimi · M0-06
- Feito: cena com três toplevels e overlay, molduras WebKit recortadas por oclusão, hit-test pelas regiões Wayland e shell preservado no topo após cliques. SDK/core e `fw-mock` ganharam utilitários puros de subtração, clip-path e hit-test com 11 testes.
- Evidência real: `target/hw-test/20261128T123750Z-704976/`; captura comprovou A<B<C<shell e o recorte das molduras; C, B, A e overlay receberam `wl_pointer.enter/button`, com `shell_on_top=true` nos quatro cliques. Regressões M0-04/M0-05 verdes no mesmo runner.
- Decisão: ADR-004 mantém subtração sequencial em retângulos disjuntos + `path(evenodd)` no DOM e hit-test top-first no compositor. Geometria dinâmica/ack fica para M0-07; integração produtiva para M1-05.
- Limite: os eventos automatizados entram diretamente no compositor e são entregues por Wayland real; não são eventos físicos/libinput. Sem alegação de scanout, DRM, múltiplos outputs ou CSD neste spike.

### 2026-11-28 · @kimi · M0-05
- Feito: `fw-shell-host` GTK4/WebKitGTK 6.0 transparente e fullscreen, HTML local sem rede, regiões de input reais e métricas; compositor mantém o plano do shell sobre novos clientes e captura o framebuffer para o teste.
- Evidência real: `tests/hardware/m0-05-shell-host.sh` validou blend alfa por pixels sobre `fw-testclient --solid`, `wl_surface.set_input_region`, 60,00 FPS na amostra e RSS de 617.684 KiB na árvore do shell (277.136 KiB no processo UI). Logs em `target/hw-test/20261128T113358Z-698094/`; regressão M0-04 também verde.
- Decisão: rascunho ADR-001 mantém a hipótese B, sem congelá-la antes da comparação A×B da M0-10. A identificação por `app_id` é apenas instrumentação do spike; produção exigirá fd privilegiado.
- Limites: amostra curta em winit 1280×800; sem cobertura de DRM/KMS, múltiplos outputs, recuperação de crash ou estabilidade prolongada. Rust 1.85.1 mantido; nenhum pacote instalado.

### 2026-11-28 · @kimi · M0-04
- Feito: spike winit/calloop com Smithay `=0.7.0`, socket Wayland, xdg-shell, popups, data-device, renderização GLES, ponteiro, eixos e foco por clique; `--command` exporta o socket para clientes.
- Compatibilidade real: `gnome-text-editor` (`org.gnome.TextEditor`) e `kate` (`org.kde.kate`) mapearam buffers e receberam foco de teclado. A mudança GTK→Qt produziu `wl_keyboard.leave` no GTK; evidências em `target/m0-04/final/` pelo teste `tests/hardware/m0-04-winit.sh`.
- Descoberta: um `dbus-run-session` novo deixou os dois aplicativos esperando a ativação de portais/serviço de segredos; reutilizar o barramento da sessão gráfica existente tornou o teste imediato e reproduzível. Isso não era falha do compositor.
- Toolchain: Rust 1.85.1 mantido; `calloop=0.14.4` e `wayland-protocols=0.32.12` no grafo compatível. O único `unsafe`, necessário ao `NoIoDrop<Display>`, ficou isolado e documentado em `fw_ipc::dispatch_clients`.
- Verificação: teste aninhado verde (`toplevels=2`, `focus_changes=2`), clippy com warnings como erros verde. Sem DRM/KMS e sem simular cobertura dos demais comportamentos da matriz COMPAT.

### 2026-11-28 · @kimi · M0-03
- Feito: bootstrap não destrutivo por padrão e `fw doctor` com diagnóstico humano/Markdown; ADR-000 registra pacotes, hardware, versões e 55 protocolos XML reais.
- Ambiente: 20 dependências obrigatórias já instaladas; nenhuma instalação executada. WebKitGTK 2.54.3, WPE 2.48.3, Mesa 25.0.7, libinput 1.28.1 e Rust 1.85.1 confirmados.
- Descoberta: no Debian trixie o módulo pkg-config é `libdrm` e o pacote GLES é `libgles-dev`; os nomes provisórios `drm`/`libgles2-mesa-dev` não foram usados.
- Verificação: `fw doctor` sem falhas; testes de versão e `scripts/check.sh` verdes. Smithay será fixado e compilado na M0-04.

### 2026-11-28 · @kimi · M0-02
- Feito: `status.py --check` detecta STATUS obsoleto sem regravá-lo; testes próprios integrados ao check.
- Runners: hardware e conformidade com descoberta de casos, build sob demanda, timeout, continuação após falha e evidências por teste; documentação em `scripts/README.md`.
- Verificação: sucesso, falha e timeout exercitados com casos temporários; `scripts/check.sh` verde. Nenhum teste real de hardware/protocolo existente ainda.

### 2026-11-28 · @kimi · M0-01
- Feito: workspaces Rust e pnpm compiláveis; sete crates; pacotes core/react/vue/vanilla/fw-mock; north-star incluído no typecheck; toolchain, licenças e lockfiles adicionados.
- Contrato: stubs `.d.ts` temporários validam todo o north-star contra `SDK-API.md`; lacunas de tipos e props documentadas e ADR-006 criado. Remoção dos stubs registrada na M1-04.
- Input: removido o keybind global `Escape`; overlays mantêm o fechamento local por `onDismiss`.
- Descobertas: Vitest 5 exige Node >=22.12; adotado Vitest 4.1.12, compatível com Node 20.19.2 e Vite 8.4.0. React 18.3.1 e TypeScript 5.6.3 foram preservados.
- Referência: o checkout de `viewport-use-como-referencia/` não contém os arquivos-fonte ou manifests; nenhum código foi reaproveitado.
- Verificação: `scripts/check.sh` verde. Próxima tarefa: M0-02.

### Início do repositório
- Documentação inicial criada: visão, arquitetura candidata, roadmap em fatias verticais, matrizes de protocolos e compatibilidade, API do SDK, exemplo-alvo (north-star).
- Nenhuma tarefa iniciada. Próxima: M0-01.
