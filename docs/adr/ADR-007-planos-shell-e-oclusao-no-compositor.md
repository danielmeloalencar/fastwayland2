# ADR-007 — Planos do shell e oclusão no compositor

- Status: aceito — substitui o modelo de composição da ADR-004; implementação na M1-13
- Data: 2026-11-29
- Tarefas: M1-12 (diagnóstico), M1-13 (implementação)
- Decisão solicitada pelo usuário após ensaios visuais de `examples/win11`

## Contexto

A ADR-004 colocou uma única surface WebKit transparente acima de todos os clientes. Para que wallpaper e molduras não escondessem as janelas, o SDK passou a recortar `<Desktop>` e cada `Window.Frame` com `clip-path` calculado a partir da geometria e da z-order replicadas no DOM.

A cena estática da M0-06 validou o mecanismo, mas o arrasto real de janelas sobrepostas na M1-12 expôs seus limites: recortes incorretos/defasados, lentidão e dependência de uma nova pintura do WebKit para convergir. Reenviar snapshots a cada movimento, limitar o envio a 16 ms, forçar redraw do widget e alterar `raise_shell()` não resolveram. Um teste unitário também confirmou que o adapter React aplicava coordenadas globais a um `clip-path` local; corrigir esse erro eliminaria um bug, mas não o acoplamento nem o custo arquitetural.

A referência `viewport-use-como-referencia/` separa fundo, clientes, molduras e overlays em elementos do compositor com ids estáveis. Consultamos `crates/viewport/src/render.rs`, `views.rs` e `state/render_frame.rs` somente como comportamento; nenhum código GPL será copiado.

## Decisão

1. **Ordem de composição por output, de baixo para cima:**
   1. regiões de fundo do shell (`Desktop`, wallpaper e widgets de fundo);
   2. para cada cliente, na z-order do compositor: surface do cliente e os elementos da moldura SSD associada;
   3. regiões `overlay` do shell (`Layer`, taskbar, menus, painéis e notificações);
   4. popups, lock e cursor, conforme os planos já previstos.
2. **Oclusão pertence ao compositor.** Uma janela superior cobre naturalmente clientes e molduras inferiores. `<Desktop>` e `Window.Frame` não aplicam mais `clip-path` para oclusão no caminho normal de janelas.
3. **Uma página por output, regiões independentes.** Mantemos ADR-001 e o `fw-shell-host` isolado. O SDK publica regiões com id estável, tipo (`background`, `frame`, `overlay`), retângulo, associação opcional a uma janela e política de input. O compositor recorta o buffer WebKit já commitado em elementos independentes; não copia a página inteira nem recria ids a cada quadro.
4. **Sem duplicação entre planos.** Regiões de moldura/overlay são excluídas do plano de fundo pelo compositor. Assim, uma moldura antiga não permanece visível no fundo enquanto seu elemento associado se move.
5. **Movimento atômico no grab.** O compositor continua sendo a autoridade da geometria. Ao mover/redimensionar um cliente, move na mesma atualização os elementos de moldura associados, usando o último buffer WebKit disponível. Commits posteriores atualizam o conteúdo sem bloquear o movimento. Wallpaper e overlays não participam dessa atualização.
6. **Transações continuam para política JS.** `setGeometry → ack` permanece útil quando o DOM precisa confirmar uma nova aparência/geometria (ADR-003), mas um grab nativo não espera commit do shell para apresentar o movimento. A regra antiga de recolocar toda a surface do shell no topo deixa de existir.
7. **Input segue a mesma ordem visual:** overlays primeiro, clientes/molduras na z-order e fundo por último. Regiões transparentes ou `passthrough` não capturam. Não se usa mais a lista global de buracos como aproximação da ordem visual.
8. **Contrato de DX preservado.** O north-star continua usando `<Desktop>`, `<WindowLayer>`, `<Window.Frame>`, `<Window.Surface>`, `<Layer>` e `<Overlay>`; a mudança ocorre no adapter SDK/compositor, sem mover aparência ou política para Rust.

## Consequências

- A ADR-004 fica superseded; suas evidências M0-06 continuam válidas apenas para a cena estática e o mecanismo antigo.
- ADR-001 permanece válida quanto ao processo separado; a decisão de tratar toda a surface como plano superior é substituída por esta ADR.
- ADR-003 permanece válida para transações iniciadas pelo JS; a sincronização de grabs nativos segue o item 5 acima.
- `subtractRect`, `visibleRegions`, `regionsToClipPath` e `hitTest` continuam utilitários públicos para previews e casos especiais, mas deixam de ser o mecanismo normal de oclusão de janelas.
- O compositor passa a ter damage por região/elemento e ids estáveis. O arrasto não deve exigir repaint do wallpaper nem recalcular caminhos CSS de todas as molduras.
- A implementação precisa cobrir winit e DRM, CSD e SSD, input, múltiplos outputs, crash/restart do host e atualização de geometria durante o arrasto.

## Aceite da migração (M1-13)

- Arrastar Evince sobre GNOME Text Editor e Kate mantém o conteúdo e as molduras corretos em todos os quadros, sem recorte fantasma ou correção tardia.
- Kate negocia `decorations: "server"` e apresenta moldura SSD visível e utilizável; GNOME Text Editor e Evince mantêm CSD.
- Taskbar e overlays permanecem acima das janelas; wallpaper permanece abaixo; cliques e teclas seguem a ordem visual.
- Evidência inclui captura sequencial durante sobreposição, não apenas logs de snapshot, e `scripts/check.sh` permanece verde.
