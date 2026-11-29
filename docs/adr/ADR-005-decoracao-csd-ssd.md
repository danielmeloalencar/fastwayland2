# ADR-005 — Decoração CSD/SSD: negociação, geometria e estados

- Status: aceito — diretriz congelada no Gate G0 (M0-11) para implementação em M1-06/M1-07
- Data: 2026-11-29
- Relacionados: ARCHITECTURE §4, SDK-API §1/`WindowState`, COMPAT.md, ADR-003, ADR-004

## Contexto
O north-star usa `<Window.Frame/>` (SSD) para janelas que aceitam decoração do servidor e `<Window.Surface/>` sozinho (CSD) para clientes que desenham a própria moldura. ARCHITECTURE §4 prevê `decorations: "server" | "client" | "none"`, decidida por negociação + política. Até M0-08 o compositor não anunciava nenhum protocolo de decoração; M0-09 instrumentou os globals e mediu GTK4/libadwaita, GTK3, Qt6 e Chromium em compositor aninhado (`target/m0-09/final2/`).

Observações medidas (detalhes em COMPAT.md):
1. **GTK4/libadwaita** e **GTK3** não criam `zxdg_toplevel_decoration_v1`: GTK4 apenas faz bind do manager KDE sem criar objeto; GTK3 cria `org_kde_kwin_server_decoration` e pede `Client`. Ambos chamam `xdg_surface.set_window_geometry` com origem deslocada dentro do buffer (GTK4 `61,55,...`, GTK3 `26,23,...`) — as margens são a sombra CSD.
2. **Qt6 (kate)** cria `zxdg_toplevel_decoration_v1` e aceita o `ServerSide` que o compositor responde. Antes da correção do spike, o kate não recebia `configure` inicial e nunca comitava: o compositor enviava o configure só no primeiro commit (M0-04 não percebeu porque só verificava `app_id`/foco).
3. **Chromium (google-chrome)** cria `zxdg_toplevel_decoration_v1`, pede `ClientSide` e responde ao `ServerSide` do compositor sem erro de protocolo.
4. `xdg_toplevel.move` e `show_window_menu` chegaram com `serial` válido, `grab=true` e `focus_matches=true` (evince, arrastando a própria decoração). Isso confirma que o mecanismo de grab do compositor precisa preservar o serial do botão — M2-01 dependerá disso também para CSD.
5. Estados `Maximized` e `TiledLeft` enviados no configure foram recebidos/assimilados por GTK4, GTK3 e Chromium (eventos de configure com `array[4]`/`array[8]`). Sem resposta do cliente, nenhum erro de protocolo apareceu.
6. **Loop de feedback:** ao responder `ServerSide` a cada `org_kde_kwin_server_decoration.request_mode(Client)` do GTK3, o cliente volta a pedir; uma execução gerou ~178 mil linhas de log em segundos. Responder somente em `new_decoration` eliminou o loop (compositor.log caiu para 82 linhas na execução final).

## Decisão
1. **Política padrão:** `decorations:"auto"` **respeita a intenção do cliente**. CSD (GTK4/libadwaita, GTK3, Chromium) não é forçado a SSD; `zxdg_toplevel_decoration_v1`/`org_kde_kwin_server_decoration` são anunciados para que o cliente possa pedir SSD, e a resposta segue `defineDesktop({ decorations })`: `"server"` responde `ServerSide`, `"client"` responde `ClientSide`, `"auto"` responde o modo pedido (ou `ClientSide` se não houver pedido). Um cliente sempre pode ignorar a resposta e desenhar a própria moldura.
2. **Anti-loop:** a resposta de decoração é enviada **uma vez em `new_decoration`** e em `unset_mode`/`decoration_destroyed` quando aplicável. `request_mode` **registra** a preferência do cliente, mas não dispara novo configure. Nunca reafirmar `ServerSide` em resposta a um `Client` repetido do protocolo KDE.
3. **Configure inicial obrigatório:** o compositor envia configure em `new_toplevel`, não somente no primeiro commit. Sem isso, Qt (que espera o configure) nunca desenha. Pedidos `move`/`maximize`/`minimize`/`show_window_menu` também recebem configure mesmo quando a política não aplica o estado — o cliente não pode ficar esperando ack (o mesmo princípio da referência, sem copiar o código dela, que é GPL-3.0).
4. **Geometria e insets:** `win.geometry` é o retângulo de `xdg_surface.set_window_geometry`; `win.bufferInsets` é a diferença entre o buffer anexado e essa geometria (lado esquerdo/superior = origem da geometria). O compositor posiciona o buffer em `geometry − insets`. Regiões de input do cliente valem dentro da geometria e das margens de resize.
5. **Estados:** `activated`, `maximized`, `fullscreen`, `resizing`, `tiled_*` e `wm_capabilities` são enviados no configure por `setGeometry(rect,{tiled})`, maximizar e snap. GTK remove sombras/cantos ao receber `tiled/maximized`. `bounds` deve ser calculado pela work area (M1-04/M2-02).
6. **Exposição no SDK:** `decorations` e `capabilities` em `WindowState` (já no contrato); eventos `grab` e `window-menu` chegam igualmente para SSD e CSD (`useWindowGrab`, `useWindowMenuRequests`). Negociação e estados são mecanismo do compositor; a política de aceitar/negar pedidos permanece em `onWindowRequest`.

## Consequências
- M1-06 deve anunciar os dois protocolos de decoração com a política acima e implementar `decoration_mode` no configure; M1-07 deve completar geometria/insets, moves/resizes e pedidos de estado. A instrumentação de spike (`FW_CSD_SPIKE=1`, comandos de controle `state`/`pointer`/`button`) fica confinada ao spike e não é a API de produção.
- O recorte de oclusão (ADR-004) usa a geometria opaca — sem sombras — para não cobrir janelas acima; o retângulo CSD é a `geometry`, não o buffer.
- O host só desenha `Window.Frame` quando `decorations:"server"`; com `ClientSide` ele renderiza apenas `Window.Surface`. Sem JS, o compositor mantém a política padrão do item 1.
- Riscos pendentes: `window-menu` e grabs em janelas CSD precisam de validação com Chrome/Qt (o spike só comprovou em GTK3); insets exatos por toolkit e sombras CSD sobre SSD ainda serão medidos em M1-07; X11/_MOTIF_WM_HINTS fica para M3-06.

## Alternativas rejeitadas
- **Sempre SSD** (abordagem do projeto de referência): contraria o contrato `decorations:"auto"` e duplicaria a moldura do Chromium/GTK. A referência é GPL-3.0-or-later; apenas o comportamento foi consultado, nenhum código copiado.
- **Ignorar negociação e depender só do protocolo xdg-decoration**: o GTK3 fala KDE legado e o GTK4 não cria objeto algum; o fast-wayland precisa cobrir os três caminhos.
- **Forçar o modo pedido pelo cliente a cada request**: gera o loop de feedback medido no item 6.
