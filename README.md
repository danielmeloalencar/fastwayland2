# fast-wayland

**SDK para criar compositores Wayland e desktops completos com JavaScript, HTML e CSS** (React, Vue ou sem framework).

- A base é **Rust + [Smithay](https://github.com/smithay/smithay)**: protocolos Wayland, input, DRM/KMS, composição, efeitos.
- A interface do desktop (decoração de janelas, barra de tarefas, menu iniciar, widgets, notificações, workspaces, lock, overview) é **código web** renderizado pelo **WebKit do sistema (Debian trixie)**. Sem Electron, sem Chromium.
- **Isto não é um compositor escrito em JavaScript.** É um SDK: o Rust implementa o mecanismo; o JS descreve aparência e política.
- Funciona com apps GNOME/GTK, Qt, X11 (XWayland) e qualquer cliente Wayland, respeitando decoração própria do cliente (CSD) ou desenhando a moldura no servidor (SSD).

```tsx
<WindowLayer layout={tiling({ gaps: 8 })} decoration={AppWindow} />
<Layer position="bottom" exclusiveZone={48}><Taskbar /></Layer>
```

## Por onde começar
- Agentes e contribuidores: **`AGENTS.md`**.
- Exemplo-alvo de como um desktop é escrito: **`docs/spec/north-star/`**.
- Referência da API do SDK: **`docs/spec/SDK-API.md`**.
- Arquitetura: `docs/ARCHITECTURE.md` · Tarefas: `docs/ROADMAP.md` · Estado: `docs/STATUS.md`.
- Protocolos Wayland: `docs/PROTOCOLS.md` · Compatibilidade de apps: `docs/COMPAT.md`.

Ambiente de desenvolvimento: Debian trixie em hardware real. O inventário verificado do host está em `docs/adr/ADR-000-ambiente.md`.

## Verificação local

```sh
scripts/bootstrap-trixie.sh --check
cargo run -p fw-cli -- doctor
pnpm install
scripts/check.sh
```

Para preparar um host novo, revise `scripts/README.md`; a instalação de pacotes só ocorre com `scripts/bootstrap-trixie.sh --install`.

Node e pnpm são usados somente para build, testes e desenvolvimento. A sessão usa Rust e o WebKitGTK do sistema.

## Licença

O código é disponibilizado sob `MIT OR Apache-2.0`; veja `LICENSE-MIT` e `LICENSE-APACHE`.
