# ADR-009 — Licenças de dependências e do projeto de referência

- Status: aceito
- Data: 2026-12-01
- Tarefas: M0-01 (lockfiles e toolchain), M1-11 (primeira dependência nova: `xcursor`)
- Regras originadas em: `AGENTS.md` ("Fontes permitidas", "Projeto de referência")

## Contexto

`AGENTS.md` manda conferir a licença antes de reaproveitar qualquer código e registrar
em `docs/adr/ADR-licencas.md`. O arquivo ainda não existia: até a M1-11 nenhuma
dependência nova tinha sido acrescentada além das do ambiente inicial, e o projeto de
referência (`viewport-use-como-referencia/`) é lido desde o início sem que o registro
estivesse em um lugar só. A M1-11 introduziu `xcursor` para desenhar o cursor do
ponteiro no DRM — a alternativa era copiar o tema/código de cursor da referência, que é
GPL e não pode entrar no nosso crate.

## Decisão

1. **Licença de cada dependência direta é registrada aqui antes do primeiro uso no
   código de runtime.** Nome, versão fixada, licença declarada no `Cargo.toml` do crate
   e o motivo de estar no workspace. Uma dependência transitiva nova só é revista se
   `cargo tree` a colocar em caminho direto ou se a licença deixar de ser permissiva.
2. **O projeto de referência é consultado, nunca incorporado.** Ele é duplamente
   licenciado (`LICENSE` + `LICENSE.GPL-3.0`); qualquer trecho copiado exigiria
   relicenciar o crate de destino. A política vigente é: ler, entender a abordagem e
   reescrever adaptando à nossa arquitetura. Registro obrigatório em `tasks/<ID>.md`,
   seção "Referência consultada".
3. **Dependências permissivas (MIT/Apache-2.0/BSD) podem ser usadas sem ADR nova.**
   Copyleft (GPL/LGPL/AGPL/MPL) exige ADR: justificar por que não há alternativa
   permissiva e como o link/isolamento preserva a licença do nosso código.
4. **Assets de temas não entram no repositório.** Cursor, ícones e papéis de parede
   vêm do sistema (Diretório de Ícones do freedesktop) em tempo de execução; nada de
   tema é versionado. Isso vale também para marcas e assets da Microsoft no
   `examples/win11`.

## Licenças registradas

| Crate | Versão | Licença declarada | Onde | Motivo |
| --- | --- | --- | --- | --- |
| `smithay` | `=0.7.0` | MIT (`LICENSE.txt`) | `fw-compositor`, `fw-drm-sys` | Compositor: backends DRM/winit, libinput, wayland-server, renderer GLES. Fixado; atualização só por tarefa dedicada. |
| `calloop` | `=0.14.4` | MIT | `fw-compositor`, `fw-ipc` | Loop de eventos do compositor e do IPC. |
| `wayland-server`, `wayland-client`, `wayland-backend` | `0.31.x` | MIT | `fw-ipc`, `fw-testclient` | Protocolo Wayland (via Smithay e direto no cliente de teste). |
| `wayland-protocols` | `=0.32.12` | MIT | `fw-testclient` | Bindings dos protocolos de teste/conformidade. |
| `xcursor` | `0.3.11` | MIT | `fw-compositor` (`src/cursor.rs`) | Ler arquivos do tema XCursor do sistema (`/usr/share/icons/<tema>/cursors`) e produzir frames RGBA com hotspot, para o compositor desenhar o ponteiro no DRM. Já estava no `Cargo.lock` via `wayland-cursor`; entrou como dependência direta em vez de copiar o tema da referência (GPL). |
| `serde`, `serde_json` | `1.0`, `1.0.145` | MIT OR Apache-2.0 | vários | Mensagens IPC e configuração. |
| `ts-rs` | `=11.0.1` | MIT | `fw-ipc` | Geração dos tipos TypeScript públicos. |
| `tracing`, `tracing-subscriber` | `0.1.41`, `0.3.20` | MIT | vários | Logs exigidos por `AGENTS.md`. |
| `libc` | `0.2.191` | MIT OR Apache-2.0 | `fw-ipc` | Socket Unix e chamadas de sessão. |
| `tempfile` | `=3.27.0` | MIT OR Apache-2.0 | `fw-testclient` | Diretórios de evidência em testes. |
| `webkit6` | `=0.5.0` | MIT (bindings) | `fw-shell-host` | Bindings do WebKitGTK do Debian trixie; a biblioteca `libwebkit2gtk` é LGPL-2.1+ e é usada como biblioteca compartilhada do sistema, sem incorporação de código. |
| `fw-*-sys` internos | — | licença do workspace | `fw-drm-sys`, `fw-wpe-sys` | Camada `unsafe` autorizada por `AGENTS.md`. |

## Consequências

- Adicionar uma dependência direta passa por este arquivo; um `Cargo.toml` novo sem
  linha aqui é um defeito de processo, não um detalhe.
- A regra 2 é o motivo de `cursor.rs` implementar a resolução de tema
  (`XCURSOR_THEME` → Adwaita → hicolor → default) por conta própria em vez de usar o
  gerenciador de cursor da referência.
- Nada de código GPL entra no workspace. Se isso mudar, a ADR correspondente deve
  indicar o crate isolado (por exemplo um `*-sys` separado) e como a distribuição
  cumpre a licença.
