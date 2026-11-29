# ADR-004 — Buracos, recorte de oclusão e hit-test

- Status: **superseded pela ADR-007** (2026-11-29) — mecanismo validado apenas para a cena estática M0-06; produção antiga na M1-05; migração na M1-13
- Data: 2026-11-28
- Tarefas: M0-06, M1-05, M1-12 (diagnóstico), M1-13 (substituição)

> A decisão abaixo é preservada como registro histórico. O arrasto de janelas sobrepostas na M1-12 mostrou recortes defasados e lentidão que não foram resolvidos por snapshots mais frequentes ou repaint do WebKit. A oclusão normal de janelas passa a pertencer ao compositor; o clipping DOM deixa de ser o modelo padrão.

## Contexto
O plano WebKit fica acima das superfícies Wayland, mas contém buracos transparentes para os clientes e molduras DOM para SSD. Sem recorte, uma moldura inferior poderia cobrir a superfície de uma janela superior. O ponteiro também precisa atravessar os buracos, respeitar o z-order e parar nas regiões interativas do shell/overlay.

## Decisão
1. **Oclusão no SDK/DOM.** Cada `Window.Frame` parte de seu retângulo opaco e subtrai sequencialmente os retângulos opacos das janelas acima. Cada subtração gera até quatro retângulos disjuntos. O resultado é aplicado como um único `clip-path: path(evenodd, ...)`, sem pintar nada quando não restam regiões. Sombras continuam fora do retângulo opaco, conforme ARCHITECTURE §3.
2. **Buracos por alpha.** As superfícies clientes continuam na pilha do compositor; o plano WebKit transparente deixa os buracos visíveis. Não é necessária uma cópia ou textura espelhada para janelas normais.
3. **Hit-test top-first.** O compositor usa `Space::element_under`, que consulta a `wl_surface.input_region`. O plano do shell declara somente chrome/overlay como entrada; os buracos ficam de fora. Cliques elevam o cliente dentro da pilha e, em seguida, recolocam o plano do shell no topo.
4. **Mesma geometria no SDK e no mock.** `@fast-wayland/core` exporta `subtractRect`, `visibleRegions`, `regionsToClipPath` e `hitTest`; `fw-mock` reexporta as mesmas implementações determinísticas. Os adapters convertem coordenadas globais para o espaço local do elemento antes de montar o `clip-path`.

## Evidência da M0-06
`tests/hardware/m0-06-occlusion.sh` abriu três clientes xdg-shell/wl_shm de 360×260, nas posições A `(120,140)`, B `(320,240)` e C `(520,340)`, além do shell com três molduras e um overlay. Evidências finais: `target/hw-test/20261128T123750Z-704976/`.

- A captura real do framebuffer confirmou A<B<C<shell: `(400,300)` mostrou B sobre A e `(600,400)` mostrou C sobre A/B.
- Os pontos `(470,300)` e `(670,400)` comprovaram que B e C recortam, respectivamente, as molduras inferiores de A e B.
- O teste injetou movimento/botão diretamente na entrada do compositor em quatro passos. Os alvos registrados foram C, B, A e Shell; cada processo recebeu `wl_pointer.enter` e `wl_pointer.button` reais no socket Wayland.
- Após cada um dos quatro cliques, o compositor registrou `shell_on_top=true`.
- Nove testes do core e dois do `fw-mock` cobriram cortes parciais/totais, não sobreposição, clip-path vazio, três janelas, overlay, input restrito e passthrough. `scripts/hw-test.sh` passou também nas regressões M0-04 e M0-05.

A injeção ocorre dentro do compositor para tornar o teste reproduzível sem `xdotool`/`ydotool` ou acesso a `/dev/uinput`; portanto, a evidência cobre hit-test, foco e entrega no protocolo, não libinput nem o caminho de eventos do hospedeiro.

## Consequências e limites
- O modelo padrão do ARCHITECTURE §3/§5 é viável no backend winit com WebKitGTK.
- A cena usa geometria estática. Atualizações transacionais durante arrasto pertencem à M0-07; IPC, holes dinâmicos e integração produtiva dos componentes pertencem à M1-02/M1-05.
- Não foram validados scanout direto, múltiplos outputs, escalas, CSD com sombras, mirrors ou DRM/KMS. A limitação conhecida de sombras CSD×SSD permanece registrada no ARCHITECTURE/COMPAT.
