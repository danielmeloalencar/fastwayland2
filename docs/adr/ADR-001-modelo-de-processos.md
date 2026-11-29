# ADR-001 — Modelo de processos do shell

- Status: aceito — hipótese B congelada no Gate G0 (M0-11)
- Data: 2026-11-28 · atualizado 2026-11-29 (M0-10)
- Tarefas: M0-05, M0-10, M0-11

## Contexto
O compositor não deve linkar WebKit nem deixar de funcionar quando a UI falhar. A hipótese B do ARCHITECTURE propõe um `fw-shell-host` separado por output, usando GTK4 + WebKitGTK 6.0, com uma WebView transparente fullscreen como cliente Wayland privilegiado. A hipótese A embute WPE no compositor e injeta os quadros por dmabuf, economizando um processo e parte da memória, mas acoplando o motor ao mesmo endereçamento do compositor. Antes de congelar a arquitetura era necessário medir as duas em RSS, latência e estabilidade prolongada.

## Evidência da M0-05 (B, amostra curta)
O teste `tests/hardware/m0-05-shell-host.sh` executou o compositor winit em 1280×800, um cliente `wl_shm` verde e o shell WebKitGTK com dois painéis semitransparentes. Evidências: `target/hw-test/20261128T113358Z-698094/`.

- A captura real do framebuffer preservou o cliente em `(500,400)` com RGB `(32,192,32)` e mediu `(111,114,49)` sob o badge e `(22,106,58)` sob o painel, confirmando blend alfa sobre o cliente.
- `WAYLAND_DEBUG=1` registrou `wl_surface.set_input_region` e os retângulos `(40,40,260,96)` e `(24,704,1232,72)`.
- A amostra do `requestAnimationFrame` da WebView registrou **60,00 FPS**; o RSS foi **617.684 KiB para a árvore do shell** e **277.136 KiB somente para o processo UI**.
- Esses números são amostra curta, não média de desempenho; RSS não é PSS e inclui páginas potencialmente compartilhadas.

## Evidência da M0-10 (A × B, 30 minutos)
Comando: `FW_M0_10_SECONDS=1800 FW_SUITE_LOG_DIR=target/m0-10/soak-30m tests/hardware/m0-10-shell-compare.sh`. A página é a mesma em ambos: um `requestAnimationFrame` que move um elemento. A mediu WPE WebKit 2.0 em processo com `wpe_view_backend_exportable_fdo_*` (SHM) e `WPE_BACKEND_LIBRARY=libWPEBackend-fdo-1.0.so`; B mediu o `fw-shell-host` WebKitGTK existente. RSS soma o processo e seus descendentes em ambos; o compositor (comum) não entra em nenhum dos dois. Evidência: `target/m0-10/soak-30m/` (`comparison.md`, `a/result.txt`, `b/rss.txt`, `b/history.txt`).

| Variante | Duração | Quadros | FPS médio | p50/p95 (ms) | RSS min/médio/máx (KiB) | Δ RSS (KiB) | Estabilidade |
|---|---:|---:|---:|---:|---:|---:|---|
| A · WPE embutido | 1800 s | 111983 | 62 | 16/17 | 62324 / 517725 / 531436 | 469112 | sem crash; amostras em 1785 s |
| B · host WebKitGTK | 1801 s | 106551 | 59 | 17/17 | 624636 / 658362 / 668112 | 43476 | sem crash; amostras em 1778 s |

A trepada de RSS de A (Δ 469112 KiB) é a subida normal do motor antes da estabilização (mínimo no início); B estabilizou com Δ 43476 KiB. Na média dos 30 min A consumiu ~517,7 MiB e B ~658,4 MiB — cerca de 21% a menos —, mas A roda dentro do mesmo processo e esse ganho não inclui o custo da integração dmabuf com o compositor. A diferença de cadência (62 × 59 FPS; p50 16 × 17 ms, p95 17 ms nos dois) não é um ganho de latência confiável: o FPS de B é derivado do contador por segundo do `fw-shell-host`, não de um traço por quadro. Ambos sobreviveram aos 30 min sem gaps de amostragem acima de 5 s.

O traço bruto de quadros de A (`frames.txt`) foi removido por um bug de cleanup do runner entre execuções; o resumo `a/result.txt`, gravado pelo próprio binário, foi preservado e é a fonte destes números. B usa o `metrics.txt` sobrescrito a cada segundo e um histórico amostrado por `scripts/lib/m0_10_rss.py`.

**O que esta comparação não prova:** a hipótese A aqui não integra os quadros ao compositor por dmabuf nem roda dentro dele — media o custo bruto do motor WPE. Latência de apresentação completa (página → compositor → tela) e recuperação de crash do host exigem M1-03/M8-02. Nenhum backend DRM/KMS foi usado.

## Decisão provisória
1. Manter a hipótese B como arquitetura de referência: `fw-shell-host` separado; o compositor continua sem dependência de GTK/WebKit.
2. Renderizar o shell como plano superior com alpha e aplicar as regiões de input declaradas pelo cliente. Novos toplevels não podem cobrir o plano do shell. **Alteração posterior (ADR-007):** o processo separado é mantido, mas a surface é recortada em regiões de fundo, molduras e overlays; somente overlays ficam acima de todos os clientes.
3. Carregar somente HTML local com CSP sem rede neste spike. O esquema `fw://`, a ponte JS e o reinício automático pertencem à M1-03.
4. **Decisão (M0-10): manter B.** A economia média de ~21% de RSS não compensa linkar WebKit ao compositor: o requisito de que um crash da UI não derrube a sessão (ARCHITECTURE §1.4) é mais forte que a economia de memória, e a medição não mostrou ganho de latência — p95 foi 17 ms nas duas, com A ainda sem integrar buffers ao compositor. A vira plano de contingência documentado se B falhar em M0-10/M1-03; o protótipo `fw-wpe-spike` fica no repositório como referência mensurável, sem entrar no caminho de produção. O congelamento formal ocorre no Gate G0 (M0-11).

### Identificação privilegiada
Neste spike o `app_id` `dev.fast_wayland.Shell` identifica o plano. Isso é suficiente para o teste, mas **não é uma fronteira de segurança**, pois outro cliente pode usar o mesmo identificador. A implementação produtiva deve usar o fd Wayland marcado como privilegiado, conforme ARCHITECTURE, e não confiar em `app_id`.

## Consequências
- O risco R2 (alpha/input-region no WebKitGTK/GTK4) deixa de ser desconhecido para o caminho Wayland aninhado testado.
- O risco R5 (memória do WebKit por output) passa a ter medição de 30 min para as duas hipóteses: ~658 MiB de árvore em B contra ~518 MiB em A, com estabilidade equivalente. B segue como arquitetura; esse custo de memória é o preço do isolamento de crash.
- A decisão de não embutir WPE evita também a necessidade de thread GLib dentro do compositor e mantém o limite de `unsafe` em crates `*-sys` sem FFI de navegador no caminho crítico.
- Ainda não há evidência para DRM/KMS, múltiplos outputs, escalas fracionárias, `fw://`, recuperação de crash ou integração dmabuf de A; nenhuma dessas capacidades é declarada por este ADR.
