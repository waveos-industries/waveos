---
type: improvement
created: 2026-12-03 22:32
source: <workspace>/compozy · 802fc1c50c2d1213601676860f35bc9291b8f9f1
---

# Pesquisar marketplace e funcionalidades premium do CompozyOS para orientar o WaveOS

Você vai realizar uma pesquisa técnica no repositório local do CompozyOS. A entrega é um relatório com evidências e um mapa de diferenças para o WaveOS. Não implemente as funcionalidades nesta tarefa.

## Contexto e objetivo

O WaveOS é uma reimplementação em Rust baseada funcionalmente no CompozyOS, com mudanças de roteamento de modelos, contexto fatiado, orçamento e workspaces descritas na proposta. A primeira interface gráfica local já existe. O usuário quer pesquisar especificamente o marketplace e as features premium do CompozyOS para orientar os próximos trabalhos.

Repositórios:

- Referência, somente leitura: `<workspace>/compozy`.
- Destino do relatório e futura implementação: `<workspace>/waveos`.

Confirme a revisão atual do Compozy antes de começar e registre-a no relatório. A revisão acima é apenas a referência observada ao preparar este prompt.

## Estado conhecido e pontos de partida

O WaveOS tem backend Rust, SQLite, execução ACP/HTTP e interface React embutida. Consulte `README.md`, `docs/proposta.md`, `crates/wave-core/`, `crates/wave-daemon/src/web/` e `web/src/` para conferir o estado atual; não considere funcionalidades equivalentes apenas porque os nomes das telas coincidem.

No Compozy, uma leitura inicial identificou:

- `internal/api/core/marketplace.go`: o handler `RefreshMarketplaceCatalog` chama `h.MarketplaceCatalog.Refresh(c.Request.Context())` e produz resultados por fonte.
- `web/src/systems/marketplace/adapters/marketplace-actions-api.ts`: a interface chama `POST /api/marketplace/refresh`, `POST /api/extensions` e `POST /api/extensions/update`.
- `internal/profile/plans.go`: `PrepareRename` prepara a renomeação de um perfil. O nome `plans.go` aqui não é evidência de planos comerciais.

Esses achados são pontos de entrada, não uma análise concluída. Ainda não foi demonstrado que exista uma edição premium própria do CompozyOS nesta revisão.

## Pesquisa 1: marketplace

Rastreie os fluxos completos da tela até o armazenamento e a execução:

1. Navegação, categorias, busca, paginação, detalhe, instalados e configurações de fontes.
2. Tipos de itens realmente suportados: extensões, plugins, skills, agentes, MCP servers, ferramentas ou outros. Separe tipos implementados de propostas e arquivos antigos.
3. Fontes e catálogos: formatos, manifests, schema/versionamento, origem dos artefatos, cache, atualização, catálogo indisponível e fontes adicionadas pelo usuário.
4. Ciclo de vida: inspecionar, instalar, configurar, habilitar, atualizar, reinstalar, desabilitar e remover. Para cada verbo, identifique quais de fato existem e seus efeitos.
5. Escopos e identidade: máquina, usuário, perfil, workspace/projeto e sessão, conforme o código. Identifique precedência, conflitos e persistência.
6. Runtime das extensões: como disponibilizam ferramentas, MCP, comandos, recursos de agentes ou views; contratos entre daemon, processos e frontend; interoperabilidade relevante para Rust.
7. Configuração e confiança: solicitação de permissões, revisão antes de executar código, referências a segredos, autenticação, aquisição de artefatos e limites de acesso.
8. Tratamento de falhas: instalação parcial, atualização em lote, rollback/compensação, recuperação após reinício, incompatibilidade e limpeza de recursos.
9. APIs HTTP/IPC/CLI, eventos ao vivo, tabelas/migrations e testes que sustentam esses comportamentos.

Pontos de partida adicionais:

- `web/src/routes/_app/marketplace*`
- `web/src/systems/marketplace/`
- `web/src/systems/settings/components/marketplace*`
- `internal/marketplace/`
- `internal/extension/marketplace*`
- `internal/daemon/marketplace*` e `internal/daemon/extensions_marketplace*`
- `internal/api/core/marketplace*`, `internal/api/contract/marketplace*` e `internal/api/spec/marketplace*`
- `internal/cli/marketplace*` e `internal/cli/extension_marketplace*`
- `internal/store/globaldb/schema/definitions/41_marketplace.sql`
- `internal/store/globaldb/queries/marketplace.sql`
- `catalog/marketplaces.json`, `catalog/v3/marketplaces.json` e os manifests efetivamente consumidos.

Confirme quais arquivos são usados no runtime atual. Siga os imports e chamadas; não limite a pesquisa à lista acima.

## Pesquisa 2: features premium

Investigue sem presumir o resultado. Determine se “premium” corresponde a:

- Um plano/edição paga do próprio CompozyOS.
- Uma funcionalidade protegida por licença, entitlement, limite de uso, configuração ou serviço comercial externo.
- Um item pago do marketplace.
- Uma assinatura ou quota do provedor de IA, sem relação com o licenciamento do CompozyOS.
- Uma proposta comercial/documental, integração de terceiros ou código de outra fase do produto.

Pesquise termos e símbolos relacionados a `premium`, `pro`, `enterprise`, `pricing`, `license`, `entitlement`, `billing`, `checkout`, `subscription`, `feature flag`, `quota`, `trial` e `upgrade`. Use o contexto das ocorrências: `subscription` também designa streams/eventos e `plan` também designa planejamento de execução. Uma correspondência de palavra não prova monetização.

Para cada funcionalidade candidata, identifique:

1. O que o usuário consegue fazer e por qual tela/CLI/API.
2. Onde o bloqueio, limite ou decisão de acesso é aplicado de verdade: frontend, backend, runtime, build ou serviço externo.
3. Qual licença/entitlement/plano determina acesso e como esse estado é obtido, validado e persistido, quando houver evidência.
4. Comportamento sem assinatura, offline, com assinatura expirada, revogada ou com limite esgotado, quando o código cobrir esses casos.
5. Quais partes estão disponíveis neste repositório e quais dependem de código ou serviços ausentes.
6. Testes que comprovam a restrição. Diferencie um badge/CTA de um controle efetivo de acesso.

Consulte também documentação e conteúdo comercial dentro do repositório, especialmente `packages/site/`, `docs/` e os arquivos de licença. Classifique cada evidência como código de runtime, teste, documentação atual, proposta ou material antigo. Não converta uma menção a produto concorrente ou à assinatura de um provedor em feature premium do CompozyOS.

Se não encontrar controles ou edição premium verificáveis, conclua isso explicitamente: “Não identifiquei features premium próprias verificáveis nesta revisão”, informando o escopo pesquisado e as lacunas. Não invente uma lista para preencher o relatório.

## Entrega

Crie somente `<workspace>/waveos/docs/research/compozy-marketplace-e-premium.md`, com:

1. Resumo dos achados e revisão analisada.
2. Arquitetura e fluxo do marketplace, com um diagrama se ajudar a explicar contratos reais.
3. Inventário de funcionalidades: comportamento, UI/API/CLI, módulos, persistência, testes e evidências `arquivo:linha`.
4. Matriz de premium/monetização: funcionalidade candidata, classificação, mecanismo real de restrição, dependência externa e evidência. Inclua itens descartados relevantes e por quê.
5. Comparação com o WaveOS: existente, parcial ou ausente, com referências nos dois repositórios. Não confunda semelhança visual com paridade funcional.
6. Recomendações de portabilidade para Rust: quais contratos precisam ser preservados, dependências entre entregas e partes que podem continuar interoperando com protocolos ou formatos existentes. Apresente alternativas e tradeoffs onde ainda não há decisão aprovada.
7. Sequência sugerida de implementação e critérios de aceite verificáveis por etapa, sem implementar.
8. Incertezas e perguntas que o repositório não permite responder.

Use referências próximas de cada conclusão, com caminhos relativos ao respectivo repositório e linhas válidas. Cite trechos curtos quando o detalhe for decisivo. Separe observações confirmadas, inferências e hipóteses. Nas funcionalidades mais importantes, siga ao menos um caminho completo UI → API → serviço/runtime → persistência/testes.

## Restrições aprovadas

- Não alterar nenhum arquivo do Compozy, nem instalar extensões ou executar scripts de instalação desse repositório.
- Não modificar código do WaveOS nesta tarefa; escrever apenas o relatório de pesquisa.
- Não fazer commits, criar remotos, publicar, abrir PRs ou fazer push. O usuário criará uma organização separada.
- Não acessar `.env`, credenciais de usuários, keychains, tokens, bancos de dados de uso real ou valores de segredos. Pesquise os contratos e referências a credenciais no código, sem ler os valores.
- Não iniciar agentes comerciais, autenticar em serviços, comprar planos ou executar chamadas que possam gerar cobrança.
- Não remover ou contornar controles de licença/entitlement; a tarefa é identificar e documentar como funcionam.
- Priorizar o repositório local. Se uma conclusão depender de serviço remoto ou código indisponível, registrar a limitação sem apresentar essa parte como verificada.
- Não iniciar testes de navegador; o usuário fará a navegação depois. Testes automatizados de código só são necessários se resolverem uma dúvida específica e puderem ser executados sem alterar a referência ou acessar serviços reais.
- Não há autorização para decidir o modelo comercial do WaveOS, copiar infraestrutura comercial externa ou implementar mecanismos de cobrança. Essas decisões ficam abertas.

Ao terminar, responda com o caminho do relatório, os principais achados e as decisões ainda necessárias. Não comece a implementação automaticamente.
