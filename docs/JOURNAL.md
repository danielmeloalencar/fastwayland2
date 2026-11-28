# JOURNAL (append-only; mais recente no topo)

Template: `### AAAA-MM-DD · @agente · <ID>` → feito · descobertas · decisões · pendências · comandos úteis.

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
