# Identidade do WaveOS: tarefas

Spec: [spec.md](spec.md). Uma tarefa por vez, com revisão antes da próxima. Cada uma termina com `make verify`, teste no navegador, nota de release quando houver mudança visível e assets reconstruídos.

| # | Tarefa | Arquivos principais | Pronto quando | Status |
|---|---|---|---|---|
| 1 | Moldura: cabeçalho com ações e status, lateral com a navegação | `web/src/app.tsx`, `web/src/styles.css` | Todas as telas abrem pela lateral, por teclado e em tela estreita; abas e divisão funcionam | concluída |
| 2 | Componente `Avatar` | `web/src/components/avatar.tsx`, `web/src/utils/` | Mesmo `id` gera o mesmo desenho; os quatro estados têm teste | concluída |
| 3 | Tela de agentes com avatares e atividade | `web/src/screens/agents.tsx` | Cards mostram estado real e continuam editáveis | concluída |
| 4 | Leitura de delegações no backend | `crates/wave-core/src/delegation.rs`, `crates/wave-daemon/src/web/` | Endpoint devolve os pares pai e filho, com teste | concluída |
| 5 | Sessões: lista em árvore e painel da tripulação | `web/src/screens/sessions.tsx`, `web/src/screens/delegation.tsx` | Três colunas, com os dois recolhimentos por largura | concluída |
| 6 | Nomes das colunas e crédito no README | `web/src/screens/sessions.tsx`, `README.md` | Textos trocados em todos os lugares onde aparecem | concluída |
| 7 | Suavizar a abertura do menu ao passar o mouse, como no ChatGPT | `web/src/app.tsx`, `web/src/styles.css` | A lateral entra e sai com transição, sem parecer brusca; com `prefers-reduced-motion` aparece direto | concluída |
