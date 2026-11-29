# ADR-003 — Transação de geometria entre DOM e superfície

- Status: aceito com alteração posterior pela ADR-007 — transações JS preservadas; grabs nativos passam a mover cliente+moldura sem aguardar commit do shell (M1-13)
- Data: 2026-11-28
- Tarefas: M0-07, M1-02, M1-05, M0-11, M1-13

> A decisão e as medições abaixo são históricas. O item 4 (recolocar toda a surface do shell no topo) e a espera de commit durante grab nativo são substituídos pela composição por regiões da ADR-007. `setGeometry → ack` continua disponível para mudanças de política/aparência iniciadas pelo JS.

## Contexto

No modelo com shell WebKit sobre os clientes Wayland, a moldura SSD é pintada no DOM e a superfície do cliente é posicionada pelo compositor. Aplicar `setGeometry` imediatamente permite que um dos dois apareça antes do outro durante um arrasto. A sincronização precisa preservar o compositor como autoridade sem exigir que o Rust conheça o DOM.

## Decisão

1. JS envia `setGeometry(serial, window, rect)` e atualiza a moldura no DOM. O compositor somente registra a geometria como pendente; nesse instante a superfície não se move.
2. Após a atualização do DOM, no próximo `requestAnimationFrame`, JS envia `ack(serial)`. A transação só fica apta depois desse ack; ack desconhecido e serial duplicado não alteram uma transação válida.
3. O compositor aplica as transações confirmadas, em ordem crescente de serial, no primeiro commit posterior do plano raiz do shell. Commits de subsurfaces são resolvidos até a superfície raiz antes dessa verificação.
4. Ao mover uma janela, o compositor recoloca o shell no topo depois de `Space::map_element`, evitando que a remapeagem eleve acidentalmente o cliente sobre o plano privilegiado.
5. O spike usa um socket Unix `SOCK_SEQPACKET` não bloqueante, modo `0600`, com pacotes JSON `setGeometry`/`ack`. Esse canal mínimo não antecipa o protocolo completo da M1-02 nem substitui o futuro fd Wayland privilegiado.
6. `@fast-wayland/core` e `fw-mock` expõem `GeometryTransactionQueue` com a mesma separação request → acknowledge → `commitShell`, inclusive ordenação por serial. Isso permite testar a política determinística sem WebKit ou GPU.

## Evidência da M0-07

`tests/hardware/m0-07-geometry-transaction.sh` executou o backend winit aninhado em Wayland, WebKitGTK e um cliente xdg-shell/wl_shm de 360×260. No serial `n`, a geometria esperada era `(118 + 2n, 139 + n)`. Evidências finais: `target/hw-test/20261128T153115Z-727258/`.

- **187 quadros capturados e validados**, cobrindo os seriais 1–120, com **zero desalinhamentos**. Em cada quadro, `(x+24,y+4)` pertencia à borda DOM dourada e `(x+24,y+24)` ao interior Wayland vermelho, com tolerância de 3 por canal.
- Os logs comprovaram `setGeometry < ack < commit` para os 120 seriais e exatamente uma aplicação por serial.
- O último ack exigiu commits de encerramento: sem uma nova alteração no DOM após o serial 120, não existia o commit posterior exigido pela transação. A cena final passou a gerar dois commits sem mudar a geometria.
- O runner completo passou também nas regressões M0-04, M0-05 e M0-06. `scripts/check.sh`, clippy, testes Rust e typecheck ficaram verdes; o core passou em 13 testes e o `fw-mock` em 3.

### Latência

Os tempos são medidos com `Instant` no compositor, do recebimento do request ou ack até a aplicação no commit. A captura por `glReadPixels` foi separada da execução sem readback para não atribuir o custo da instrumentação à transação.

| Execução | Intervalo | Mediana | p95 | Máximo |
|---|---|---:|---:|---:|
| Com readback | `setGeometry` → commit | 123,608 ms | 171,159 ms | 212,359 ms |
| Com readback | ack → commit | 75,300 ms | 84,743 ms | 209,040 ms |
| Sem readback | `setGeometry` → commit | **36,651 ms** | **66,403 ms** | **66,682 ms** |
| Sem readback | ack → commit | **20,625 ms** | **33,167 ms** | **33,341 ms** |

Na execução sem readback, a mediana request→commit corresponde a aproximadamente 2,2 quadros a 60 Hz e ack→commit a 1,2 quadro. Isso valida a ordem de grandeza prevista, mas não estabelece latência constante nem um limite de p95 para produção.

## Consequências e limites

- A transação elimina o desalinhamento observável na cena testada sem mover a política de arrasto para o Rust.
- A evidência cobre um arrasto sequencial de uma janela, um output e escala 1. Não cobre arrastos concorrentes, resize, CSD, escalas fracionárias ou múltiplos outputs.
- `app_id` identifica janelas somente neste spike e não é fronteira de segurança. Autenticação do shell, ciclo de vida do IPC, backpressure e integração de `win.setGeometry()` pertencem à implementação produtiva.
- O teste usa backend aninhado e readback do framebuffer. Não há alegação de DRM/KMS, scanout direto, eventos físicos/libinput ou estabilidade prolongada.
- O ADR permanece rascunho até a revisão de arquitetura no Gate G0 (M0-11).
