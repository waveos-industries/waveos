# Identidade do WaveOS: spec

Status: aprovada em 2026-12-12. Direção visual escolhida: opção **C** com avatares **Cristas**.

## Objetivo

Dar ao WaveOS uma cara própria antes da v0.1.0. Hoje a moldura e o quadro lembram demais o CompozyOS. O app deve manter a ideia (acompanhar e conduzir vários agentes) com desenho diferente.

## Escopo

1. Moldura: cabeçalho com ações e status, lateral só com a navegação.
2. Sessões em três colunas, com a tripulação (subagentes) à direita.
3. Avatares animados.
4. Tela de agentes com avatar e onda de atividade.
5. Nomes das colunas do quadro.
6. Crédito ao CompozyOS no README.

## Fora de escopo

- Mudar o conteúdo de Visão geral, Tarefas, Automações, Workspaces, Arquivos, Terminal, Marketplace, Uso e Configurações. Elas só passam a viver na moldura nova.
- Trocar cores, temas, fontes ou logo.
- Desktops em janelas, agentes "sempre ligados" e qualquer função nova de agente.
- Novas dependências no frontend.

## 1. Moldura

Revisada em 2026-12-13: a navegação no topo e a lateral com tudo foram testadas e descartadas.

- O cabeçalho volta a ter marca, projeto, perfil, "Nova tarefa", "Planejar", estado da conexão, cor, decisões pendentes, tema e busca.
- A barra lateral tem só a navegação, com ícone e nome, em três grupos: Trabalho, Agentes e Projeto. Os itens ficam recuados sob o título do grupo. Configurações fica só no rodapé.
- Ao passar o mouse num item, o nome aparece ao lado da barra, sem cobrir os outros itens.
- A barra pode ser recolhida para só ícones, e a escolha fica salva. Recolhida, passar o mouse no botão de expandir a mostra por cima do conteúdo até o mouse sair; o clique a fixa. Ela abre e fecha com uma transição curta, desligada com `prefers-reduced-motion`.
- Abaixo de 800 px a barra abre por um botão de menu no cabeçalho.
- As abas e a divisão de painéis continuam. O layout salvo em `localStorage` segue válido.

## 2. Sessões

Três colunas quando há uma sessão aberta:

- **Esquerda, sessões:** "Precisa de você" fixo no topo; abaixo, as demais. Nos dois blocos, as subtarefas ficam recuadas sob a tarefa que as delegou.
- **Centro, conversa:** a sessão atual, sem mudança de comportamento. Onde houve delegação aparece uma linha curta que aponta para o painel.
- **Direita, tripulação:** uma linha por subtarefa (avatar, título, agente, estado) e o cancelamento que hoje está em "Subtarefas delegadas". Sem delegação, mostra o agente da sessão.

Quando o painel tem menos de 1000 px, a tripulação e os detalhes viram um bloco recolhível acima do campo de mensagem. Abaixo de 700 px a lista também se recolhe. A medida é a do painel, não a da janela, para valer com o painel dividido.

O quadro (kanban) e a lista continuam como visões de Sessões sem sessão aberta.

### Dados

- Tripulação: os pares de `GET /api/delegations` cruzados com as tarefas do snapshot. O cancelamento usa `POST /api/runs/{id}/children/cancel`, já existente.
- Árvore da lista: o snapshot não diz quem delegou o quê. Uma leitura só de consulta, `GET /api/delegations`, devolve os pares `parent_task_id` e `child_task_id`.

## 3. Avatares (Cristas)

- Componente único `Avatar`, em SVG com animação em CSS, sem biblioteca e sem arquivos de imagem.
- Desenho: corpo em forma de crista de onda, dois olhos redondos e boca ondulada.
- A cor e o formato da crista saem do `id` do agente, então o mesmo agente tem sempre o mesmo avatar. Nada é salvo.
- Estados:

| Estado | Quando | Animação |
|---|---|---|
| Trabalhando | tem tarefa em estado ativo | balanço e piscadas |
| Precisa de você | tem tarefa em `NeedsYou` | boca reta e ponto pulsando |
| Descansando | nenhum dos anteriores | balanço lento, olhos fechados |
| Pausado | instância recorrente desativada | parado |

- Com `prefers-reduced-motion`, nada se move.
- O estado também aparece em texto ou `aria-label`; nunca só por cor ou movimento.

## 4. Tela de agentes

Cards em grade com linhas retas: avatar, nome, o que está fazendo, tier e transporte, e a onda de atividade dos últimos 7 dias (`GET /api/activity`, já usado) na base. Criar, editar e configurar continuam como hoje.

## 5. Nomes

| Hoje | Novo |
|---|---|
| Precisa de você | Sua vez |
| Em execução | Em curso |
| Planejadas | Na fila |
| Concluídas | Entregues |

## 6. Crédito

Uma seção curta no README: o WaveOS é inspirado no CompozyOS, com link. Se for confirmado código, skill ou ícone copiado, o aviso de licença correspondente entra junto.

## Abordagens consideradas

- **A, barra lateral única:** a mais barata, mas a mais parecida com a referência.
- **B, raias e dock:** a mais diferente, mas a conversa perde altura.
- **C, tripulação à direita (escolhida para Sessões):** separa a conversa do acompanhamento dos subagentes e muda o desenho sem perder espaço vertical.

## Critérios de aceite

- Nenhuma tela perde função que tem hoje.
- Os temas claro e escuro e as três cores funcionam.
- A UI funciona por teclado, e o layout salvo por quem já usa o app abre sem erro.
- `make verify` passa e os assets embutidos são reconstruídos.
- Cada mudança visível tem sua nota em `.release-notes/`.
