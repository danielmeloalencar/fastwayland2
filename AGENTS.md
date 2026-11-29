# AGENTS.md — leia isto primeiro (humanos e agentes de IA)

## O que é
**fast-wayland** é um **SDK para criar compositores Wayland e desktops completos em JavaScript/HTML/CSS** (React, Vue, vanilla). Base em Rust + Smithay; UI em **WebKit do Debian trixie**. Meta: um desktop completo, estilo Windows, escrito com a facilidade do código em `docs/spec/north-star/`.

## O que NÃO é
- **Não é um compositor escrito em JavaScript.** Compositor = Rust. JS = aparência e política.
- Não é um sistema de temas. Criar > customizar: se existe em React, existe no seu desktop.
- Não é navegador nem wrapper de apps web. **Proibido:** Electron, Chromium/CEF, Tauri/wry, Node em runtime de sessão (Node/pnpm só em build/dev).

## Fontes permitidas
Especificações (wayland, wayland-protocols, freedesktop.org, XMLs em `/usr/share/wayland-protocols`),
documentação do Smithay, do WebKitGTK/GTK4 e do Rust, este repositório e o
**projeto de referência em `viewport-use-como-referencia/`** (somente leitura).
Não use outras fontes de código de terceiros.

### Projeto de referência (`viewport-use-como-referencia/`)
- Antes de implementar qualquer capacidade, **procure nele como o problema foi resolvido**
  (protocolo, janela, input, decoração, serviço, UI) e leia o código relevante.
- Registre no `tasks/<ID>.md`, seção "Referência consultada": arquivos lidos, a abordagem
  usada lá, o que serve e o que não serve para o fast-wayland, e por quê.
- A referência **informa** a solução, mas não a dita: a arquitetura (ARCHITECTURE.md),
  o contrato de DX (north-star) e a SDK-API.md prevalecem em caso de divergência.
- Nunca altere a pasta. Não copie trechos extensos: reescreva adaptando à nossa arquitetura.
  Antes de reaproveitar qualquer código, confira a licença e registre no
  `docs/adr/ADR-licencas.md`.
- Se a referência não resolve o problema, ou resolve de forma incompatível, registre isso
  no JOURNAL.

## Ordem de leitura (obrigatória)
1. `docs/STATUS.md` → onde estamos e próxima tarefa.
2. `docs/JOURNAL.md` → últimas 5 entradas.
3. `docs/ARCHITECTURE.md` → arquitetura, decoração CSD/SSD, riscos.
4. `docs/spec/north-star/README.md` e o código em `docs/spec/north-star/src/` → **contrato de DX**.
5. `docs/spec/SDK-API.md` → API pública.
6. `docs/ROADMAP.md`, `docs/PROTOCOLS.md`, `docs/COMPAT.md`.

## O exemplo-alvo é um contrato
`docs/spec/north-star/` é um desktop completo e funcional (taskbar, menu iniciar, workspaces, bandeja, notificações, configurações rápidas, widgets, lock, overview, snap, menu de janela, SSD+CSD). Regras:
- **Se o SDK não suporta algo que o exemplo usa, implemente o SDK. Não altere o exemplo para contornar.** Mudar o exemplo exige ADR.
- O exemplo deve **compilar contra os tipos do SDK** (`pnpm -r typecheck` inclui `docs/spec/north-star`, a partir de M0-01).
- `examples/win11` nasce como cópia do north-star (M1-10) e evolui até paridade visual/funcional com um desktop estilo Windows 11 (sem marcas/assets da Microsoft).

## Fatias verticais (regra de ouro do roadmap)
Toda tarefa que dá ao compositor uma capacidade nova entrega **juntas**: (C) Rust, (S) API no SDK + `fw-mock` + testes, (E) uso no `examples/win11` ou no north-star. Capacidade sem API no SDK não está pronta. Marque camadas na tarefa: `[C][S][E]`.

## Protocolos e compatibilidade (desde o início)
- `docs/PROTOCOLS.md` lista todos os protocolos Wayland a suportar, com marco. Um protocolo só vira `[x]` com: implementação + teste de conformidade (`scripts/conformance.sh`) + exposição no SDK quando aplicável.
- `docs/COMPAT.md` é a matriz de apps (GNOME, GTK3, Qt, navegadores, Office, jogos, X11). Toda tarefa de janela/input roda a matriz relevante e registra o resultado.
- Apps GNOME/Qt que desenham a própria decoração (CSD) **têm que funcionar completos**: mover, redimensionar, menu de janela, botões, maximizar/restaurar, snap. Ver ARCHITECTURE §4.

## Protocolo de sessão
1. Escolha a primeira tarefa `[ ]` do ROADMAP com `deps` todas `[x]` (`python3 scripts/status.py` mostra a sugerida).
2. **Claim:** troque `[ ]` por `[~ @seu-id AAAA-MM-DD]` e faça commit `claim: <ID>`. Claims > 48h sem commit podem ser retomados.
3. Crie `tasks/<ID>.md` a partir de `tasks/_TEMPLATE.md`.
3b. **Consulte a referência:** busque em `viewport-use-como-referencia/` como cada parte da
    tarefa foi resolvida e preencha "Referência consultada" em `tasks/<ID>.md` antes de codar.
4. **Base da branch:** atualize `master` com a última task concluída e crie `task/<ID>` a partir desse `master`
   (`git checkout master && git merge --ff-only task/<última>`; rode `scripts/check.sh`). Nunca crie uma
   branch de task filha de outra `task/*`: isso empilha o trabalho e deixa `master` parado no contrato inicial.
5. Implemente em branch `task/<ID>`; commits `<ID>: …`.
6. Rode `scripts/check.sh` (verde obrigatório; também detecta STATUS desatualizado sem regravá-lo). Testes que exigem GPU/TTY: `scripts/hw-test.sh`, com evidência no log da tarefa. Conformidade: `scripts/conformance.sh`. Contrato, logs e segurança dos runners: `scripts/README.md`.
7. Feche: `[x]`, `python3 scripts/status.py` (regenera STATUS), entrada no JOURNAL, commit `done: <ID>`.
   Integre em seguida: `git checkout master && git merge --ff-only task/<ID> && scripts/check.sh`.
   As branches `task/*` **não são apagadas** sem autorização: ficam como histórico/auditoria. Push é feito pelo humano.
8. Travou: troque para `[!]`, registre sintoma/hipóteses/tentativas no JOURNAL, crie tarefa filha se preciso.
Trabalho novo descoberto vai para o ROADMAP (formato abaixo), nunca para TODOs soltos.

Formato de linha (validado por `status.py --check`):
`- [ ] ID · título [C][S][E] · deps: ID1, ID2 (ou —) · aceite: critério verificável`

## Definition of Done
- Aceite demonstrado (teste automatizado ou evidência registrada).
- `scripts/check.sh` verde; north-star ainda compila.
- API nova documentada em `docs/spec/SDK-API.md`; mock atualizado.
- PROTOCOLS/COMPAT atualizados quando aplicável.
- STATUS e JOURNAL atualizados. Sem `todo!()`/`unimplemented!()`/`unwrap()` novos em runtime.
- Branch da task integrada em `master` com `git merge --ff-only` e `scripts/check.sh` verde após o merge; branches antigas preservadas para auditoria.
- Seção "Referência consultada" preenchida na tarefa.

## Regras de engenharia
- **Mecanismo no Rust, política no JS.** Compositor é a autoridade do estado. JS pede, Rust valida e aplica. Sem página JS, o compositor segue funcional com política padrão.
- O compositor **nunca** cai por erro do JS/WebKit. Crash do shell-host ⇒ reinício automático; janelas dos clientes permanecem.
- `unsafe` só em crates `*-sys` e `fw-ipc`, com `// SAFETY:`. Sem `unwrap/expect` em runtime.
- `rust-toolchain.toml` pinado (preferir a versão do Debian trixie salvo ADR). `Cargo.lock` versionado. Smithay pinado e atualizado só por tarefa dedicada. Se um protocolo faltar no Smithay, implementar em `crates/fw-protocols`.
- Logs com `tracing`. Tipos Rust↔TS **gerados** (`packages/core/src/generated/`, nunca editar à mão).
- Conteúdo do WebKit só de `fw://` (bundle local), CSP restritiva, sem rede por padrão.
- Nomes/versões de pacotes Debian e de protocolos **sempre verificados** na máquina (`apt-cache policy`, `ls /usr/share/wayland-protocols`) antes de assumir.

## Segurança do hardware real
- Antes de `fw run` em TTY: SSH de outra máquina ou atalho de emergência `Ctrl+Alt+Shift+Esc` + watchdog ativos. Nunca testar DRM/KMS novo sem saída de emergência.
- Preferir `fw dev` (compositor aninhado) para o que não for backend DRM.

## Estrutura
```
crates/    fw-compositor fw-protocols fw-ipc fw-shell-host fw-services fw-cli fw-testclient (+ *-sys)
packages/  core react vue vanilla fw-mock create-fast-wayland
examples/  minimal-wm  win11
docs/      STATUS JOURNAL ARCHITECTURE ROADMAP PROTOCOLS COMPAT spec/{SDK-API.md,north-star/} adr/
tasks/     _TEMPLATE.md <ID>.md
scripts/   check.sh status.py hw-test.sh conformance.sh bootstrap-trixie.sh README.md lib/ tests/
tests/     hardware/ conformance/
```
