# ADR-008 — Autoridade do estado, stubs explícitos e limites do envelope do SDK

- Status: aceito
- Data: 2026-11-30
- Tarefas: M1-14 (registro e hardening inerte), M2-14 (autoridade/store/publicação), M2-15 (efeitos e envelope v2), M4-02 (launch real)
- Complementa: ADR-003 (transações de geometria) e ADR-007 (composição por regiões)

## Contexto

O SDK mínimo cresceu até sustentar o desktop e os aceites visuais da M1-13, mas ainda conserva decisões provisórias que o tipo público não deixa evidentes:

- `useShell().launch` despachava `close` com o appId/comando no campo `window`; além de não lançar, podia fechar uma janela indevidamente.
- `moveToWorkspace`, `moveToOutput` e `setAlwaysOnTop` alteram o store compartilhado com o mock; `restore` usa diretamente `setGeometry`. O compositor e o adapter passam a disputar a autoridade do estado.
- O store de produção é o store do mock, com assinatura pelo snapshot inteiro. A publicação percorre toda a árvore e cria ids sequenciais para conteúdo extra de overlays, que mudam sob remount/reordenação.
- O envelope de regiões representa retângulo, flags de input e raio. Sombras fora do retângulo são recortadas, blur CSS não alcança buffers de clientes e transforms não têm representação no mecanismo.
- Hooks de apps, tray, screenshot, keybinds e sessão contêm respostas vazias ou sempre bem-sucedidas sem avisar o desktop.

Essas dívidas não justificam mudar a maquinaria visual validada imediatamente antes do Gate G1. A M1-14 fica restrita a documentação, neutralização do comando incorreto e avisos; qualquer mudança de implementação que afete estado/renderização será feita depois do G1 e revalidará todos os aceites visuais da M1-13.

## Decisão

1. **O Rust é a autoridade única do estado das janelas.** O SDK de produção pede mudanças por comandos e reflete snapshots/eventos do compositor. Não deve mutar localmente `workspaceId`, `outputId`, `alwaysOnTop`, minimização, restauração ou outra propriedade de janela como se a operação já tivesse sido aplicada. O mock poderá simular essas transições somente em uma implementação separada e explícita, sem reutilizar o caminho de produção. A M2-14 ligará `moveToWorkspace`, `moveToOutput`, `setAlwaysOnTop` e `restore` aos comandos reais e separará os stores.

2. **Stub nunca pode executar uma operação perigosa ou afirmar sucesso silenciosamente.** Enquanto a capacidade não existir, o contrato permanece tipado, mas a implementação é marcada com JSDoc `@notImplemented` e emite `console.warn` no máximo uma vez por API em cada módulo carregado. Um no-op avisado é preferível a um comando semanticamente incorreto. Em particular, `useShell().launch` não emite `close` nem outro comando wire na M1-14. O launch real, com índice `.desktop`, validação/permissões e comando próprio, pertence à **M4-02**; não será antecipado no Rust nesta tarefa.

3. **O store de produção terá subscription por fatia.** Seletores não devem rerenderizar a árvore para qualquer fatia alterada. `applySnapshot`, notificações, capturas de moldura e publicação continuarão preservando a ordem visual da ADR-007. A separação do mock, as assinaturas e a publicação incremental serão implementadas juntas na M2-14, com testes e medição de publicação com N janelas.

4. **Ids de regiões derivam de identidade estável do componente.** Conteúdo de overlay não usará um contador global de descoberta como identidade semântica. A M2-14 definirá ids por chave estável do componente (compondo output/tipo/chave quando necessário), preservando identidade sob reordenação e fazendo remount intencional produzir uma identidade previsível. Colisões devem ser detectáveis; a ordem de varredura não pode mudar o id de outra região.

5. **O envelope atual é um subconjunto retangular da aparência.** `rect` e `radius` descrevem recorte e cantos; não prometem transportar `box-shadow`, `backdrop-filter`, opacidade ou transforms para a cena de clientes. Efeitos que extrapolam esse subconjunto exigem mecanismo no compositor e envelope tipado, não heurísticas baseadas em CSS medido. A M2-15 projetará o envelope v2 para sombra, blur e transforms/animações, incluindo expansão de damage/input quando aplicável e sem crop incorreto.

6. **Mudanças visuais exigem ensaio.** Documentação, JSDoc, avisos e a remoção do `close` stray são Tier 0. Alterações em dispatch/store/snapshots/publicação/WindowLayer, grabs, minimize/restore, z-order, regiões ou mutações de janela são Tier 1. M2-14 e M2-15 só fecham após ensaio visual aninhado e aceite do usuário; M2-14 reconfirmará todos os pontos da M1-13.

## Consequências

- A M1-14 pode fechar sem ensaio visual porque não altera nenhum caminho de renderização ou estado de janela: `launch` deixa de emitir um comando e os demais stubs apenas avisam.
- O comportamento de launch fica honestamente indisponível até M4-02; atalhos que o chamam não fecharão mais janelas, mas também ainda não abrirão aplicativos.
- As APIs existentes não mudam de assinatura. Avisos deduplicados tornam limitações observáveis sem gerar spam por render.
- M2-14 e M2-15 são dependentes do Gate G1. M2-10 e W11-02 passam a depender do mecanismo/envelope de efeitos da M2-15, evitando implementar blur ou animações sobre um contrato insuficiente.
- Nenhum aceite visual da M1-13 será considerado revalidado por testes unitários ou logs. A revalidação humana permanece obrigatória nas tarefas Tier 1.
