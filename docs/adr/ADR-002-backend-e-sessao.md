# ADR-002 — Backends e sessão do compositor

- Status: aceito (congelado no Gate G0, M0-11)
- Data: 2026-11-29
- Tarefas: M0-04, M0-08, M1-01, M1-09

## Contexto
Um compositor Wayland precisa de dois modos de execução: aninhado para desenvolvimento e testes, e direto em DRM/KMS para a sessão real. O modo direto troca VT, abre `/dev/dri/card*`, negocia master via libseat e precisa devolver o console ao desktop sem perder input. M0-04 provou o caminho aninhado com Smithay 0.7 e GTK/Qt reais; M0-08 provou o caminho DRM com watchdog e saída de emergência após várias iterações.

## Evidência
- `target/hw-test/20261128T174011Z-748339/`: backend winit, xdg-shell, gnome-text-editor e kate abrindo e recebendo foco; 5 PASS e 1 SKIP (DRM não coberto).
- `target/m0-08-tty/20261129T061827Z-19135/` (monitor root `target/m0-08-monitor/20261129T061740Z-17970/`): `drm_tty=ok`, `session_stability=ok`, três saídas com `exit_status=0`, atalho/SSH/watchdog comprovados, backend **logind** validado, modesets sem erro, `vt_restore=ok origin=final method=logind_activate`, `vt_handoff=final_only`, sem greeter novo e sem SAK no journal.
- O atalho antigo `Ctrl+Alt+Shift+Esc` é uma Secure Attention Key do console: `k_spec()` processa `K_SAK` mesmo em `VC_OFF`, então o logind abria o GDM. O atalho passou a ser **Super+Shift+E**, interceptado no compositor antes do cliente.

## Decisão
1. **Dois backends selecionáveis**, winit por padrão (`fw dev`, spikes, CI) e DRM/KMS para a sessão real (`fw run`). A seleção é explícita na CLI/config; M1-01 consolida o estado comum dos dois.
2. **libseat com backend logind** é o único caminho validado neste host. `auto` e `seatd` não têm evidência e não devem ser apresentados como suportados; forçar `LIBSEAT_BACKEND=logind` é permitido, `auto` não é nome de backend e faz `Seat::open` falhar.
3. **Saída de emergência obrigatória antes de qualquer ensaio DRM:** acesso SSH de outra máquina ou atalho físico `Super+Shift+E` + watchdog independente, com restauração do VT de origem. Nunca repetir ensaio às cegas após revogação de master.
4. **Teardown explícito:** restaurar o estado KMS com o dispositivo ainda ativo, depois `device.pause()`, só então derrubar a superfície; confiar apenas no `Drop for AtomicDrmDevice` não é suficiente no Smithay 0.7 pinado. Erros de `set_crtc`/page flip com `PermissionDenied`/`DeviceInactive` são transitórios: pausa e retentativa pelo event loop, sem encerrar.
5. **Escopo do spike:** um dispositivo, um conector, um output. Hotplug, multi-output, escalas e scanout direto ficam para M1-09/M5-05. A sessão `.desktop`, integração com display manager e `fw install-session` ficam para M1-09/M7-04.
6. **Segurança do código:** `unsafe` restrito a `fw-drm-sys`/`fw-ipc`, com `// SAFETY:`; nenhum `unwrap`/`expect` em runtime; logs por `tracing`; Smithay fixado em `=0.7.0` e atualizado só em tarefa dedicada.

## Consequências
- O compositor sobe e desce em winit sem nenhum privilégio, o que mantém development loop e CI rápidos e reproduzíveis.
- A sessão real depende de logind, VT e DRM; falha de init ou de teardown é erro de processo, não silenciada.
- O projeto de referência usa libseat e restauração explícita similar, com fork do Smithay para atomic-exit-restore; não adotamos o fork nem copiamos código GPL.
