# ADR-001 — Modelo de processos do shell

- Status: rascunho — hipótese B validada para alpha e input; decisão final no Gate G0
- Data: 2026-11-28
- Tarefas: M0-05, M0-10, M0-11

## Contexto
O compositor não deve linkar WebKit nem deixar de funcionar quando a UI falhar. A hipótese B do ARCHITECTURE propõe um `fw-shell-host` separado por output, usando GTK4 + WebKitGTK 6.0, com uma WebView transparente fullscreen como cliente Wayland privilegiado. Antes de congelar essa arquitetura era necessário demonstrar composição alfa, regiões de input e custo real de memória.

## Evidência da M0-05
O teste `tests/hardware/m0-05-shell-host.sh` executou o compositor winit em 1280×800, um cliente `wl_shm` verde e o shell WebKitGTK com dois painéis semitransparentes. Evidências: `target/hw-test/20261128T113358Z-698094/`.

- A captura real do framebuffer do compositor preservou o cliente em `(500,400)` com RGB `(32,192,32)` e mediu `(111,114,49)` sob o badge e `(22,106,58)` sob o painel, confirmando blend alfa sobre o cliente.
- `WAYLAND_DEBUG=1` registrou `wl_surface.set_input_region` e os retângulos `(40,40,260,96)` e `(24,704,1232,72)`.
- A amostra do `requestAnimationFrame` da WebView registrou **60,00 FPS**; o RSS foi **617.684 KiB para a árvore do shell** e **277.136 KiB somente para o processo UI**. A árvore inclui os processos WebKit descendentes vivos no instante da amostra.
- `scripts/hw-test.sh` executou também a regressão M0-04 e passou nos dois casos.

Esses números são uma amostra curta no backend aninhado, não uma média de desempenho nem um resultado de DRM/KMS. FPS mede os callbacks da WebView, não a latência completa do compositor. RSS não é PSS e inclui páginas potencialmente compartilhadas.

## Decisão provisória
1. Manter a hipótese B como arquitetura de referência: `fw-shell-host` separado; o compositor continua sem dependência de GTK/WebKit.
2. Renderizar o shell como plano superior com alpha e aplicar as regiões de input declaradas pelo cliente. Novos toplevels não podem cobrir o plano do shell.
3. Carregar somente HTML local com CSP sem rede neste spike. O esquema `fw://`, a ponte JS e o reinício automático pertencem à M1-03.
4. Na M0-10, comparar esta implementação com a hipótese A em RSS, latência e estabilidade de 30 minutos. A decisão final será tomada somente na M0-11.

### Identificação privilegiada
Neste spike o `app_id` `dev.fast_wayland.Shell` identifica o plano. Isso é suficiente para o teste, mas **não é uma fronteira de segurança**, pois outro cliente pode usar o mesmo identificador. A implementação produtiva deve usar o fd Wayland marcado como privilegiado, conforme ARCHITECTURE, e não confiar em `app_id`.

## Consequências
- O risco R2 (alpha/input-region no WebKitGTK/GTK4) deixa de ser desconhecido para o caminho Wayland aninhado testado.
- Ainda não há evidência para DRM/KMS, múltiplos outputs, escalas fracionárias, `fw://`, recuperação de crash ou estabilidade prolongada; nenhuma dessas capacidades é declarada por este ADR.
