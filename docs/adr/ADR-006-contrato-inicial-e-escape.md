# ADR-006 — Contrato inicial do SDK e Esc local nos overlays

- Status: aceito
- Data: 2026-11-28
- Tarefa: M0-01

## Contexto
O north-star é o contrato de DX, mas ainda não existiam declarações TypeScript do SDK para validá-lo. A primeira checagem também identificou um keybind global `Escape`, que interceptaria a tecla antes dos aplicativos clientes. Os overlays já documentam fechamento local por `Esc` através de `onDismiss`.

## Decisão
1. Remover `useKeybind("Escape", closePanel)` do north-star. Não há substituto global: cada `Overlay` fecha com `Esc` por `onDismiss`, enquanto os aplicativos continuam recebendo a tecla normalmente.
2. Usar stubs `.d.ts` temporários em `packages/react` somente na M0-01. Eles validam a coerência estática entre north-star e `SDK-API.md`, não constituem implementação do SDK nem do `fw-mock` e serão removidos na M1-04.
3. Completar a especificação com os tipos exportados, props DOM, children, seletores, setters funcionais, retornos e nullabilidade usados pelo north-star, incluindo `cx` e `Window.Preview.className`.
4. Não inventar formatos ainda não necessários: `App.actions` e `Notification.timestamp` permanecem `unknown` até as tarefas dos respectivos serviços.
5. Manter as versões de React já previstas pelo north-star; Node, pnpm, Vite e Vitest são ferramentas de desenvolvimento, nunca dependências do runtime da sessão.

## Consequências
- `pnpm -r typecheck` passa a verificar o contrato de DX desde a M0-01.
- Mudanças futuras de comportamento do SDK continuam exigindo implementação real, mock e testes nas tarefas correspondentes.
- Nenhum atalho global de `Escape` poderá ser reintroduzido no exemplo; atalhos globais precisam ser justificados sem roubar teclas essenciais dos clientes.
