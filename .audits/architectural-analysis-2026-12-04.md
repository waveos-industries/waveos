# WaveOS — diagnóstico inicial

Data: 2026-12-04.

Este primeiro passo cobre a estrutura do workspace, o fluxo principal de execução, as rotas de arquivos e terminal e o estado do frontend. Não é uma auditoria exaustiva de todos os arquivos ou exports. Alterações preexistentes foram preservadas.

Skills aplicadas: `find-rules`, `architectural-analysis`, `no-workarounds` e `verification-before-completion`, da pasta `.agents/skills`.

## Achados

### 1. Alta — ocultação de credenciais não acompanha toda a configuração

Referências: `crates/wave-core/src/provider.rs:254`, `crates/wave-core/src/engine.rs:307`, `crates/wave-core/src/engine.rs:366`, `crates/wave-daemon/src/web/terminal.rs:26` e `crates/wave-daemon/src/web/files.rs:106`.

`Model.api_key_env` permite qualquer nome de variável. Entretanto, vários caminhos passam somente `WAVE_API_KEY` para `redact`. A função também procura TOKEN, SECRET, PASSWORD e API_KEY no nome das variáveis, mas uma credencial configurada como `PROVIDER_AUTH` fica fora desse filtro. Seu valor pode alcançar evidências, eventos, respostas de arquivos e o histórico persistido do terminal. O resumo final do agente já usa `model.api_key_env`, mostrando uma aplicação inconsistente da mesma regra.

Confiança alta por inspeção. Não foram consultados valores reais de credenciais nem demonstrada exposição de dados reais. Correção sugerida: construir uma política de ocultação a partir dos modelos e agentes configurados e aplicá-la antes da persistência e das respostas. Testar somente com valores fictícios.

### 2. Média — salvar novamente pode restaurar o conteúdo original

Referência: `web/src/workspace.tsx:27`.

O textarea mostra `value ?? saved ?? data.content`, mas `save()` envia `value ?? data?.content ?? ''`. Após editar e salvar, entrar novamente em edição e clicar em Descartar limpa `value`, preservando `saved`. Ao reabrir e salvar sem digitar, a tela mostra a versão salva, mas a requisição envia a versão original de `data.content`.

Confiança alta por inspeção; reprodução em navegador ainda pendente. Correção sugerida: manter uma única representação do conteúdo atual e usar a mesma origem para exibição e gravação. Cobrir a sequência editar → salvar → editar → descartar → editar → salvar.

### 3. Média — falhas na persistência de atividade são ignoradas

Referência: `crates/wave-core/src/engine.rs:349` (`persist_update`).

As chamadas a `store.record` para `agent_chunk` e `tool_activity` descartam seus erros com `let _ =`. Uma falha no SQLite pode eliminar partes do histórico enquanto a execução prossegue sem sinalizar a perda. Isso enfraquece a rastreabilidade que a interface promete.

Confiança alta quanto ao descarte; o comportamento desejado diante da falha precisa ser definido. Propagar o erro exige cuidar também do encerramento do agente e do estado da tarefa.

## Estrutura e manutenção

As responsabilidades principais estão separadas entre core, ACP, daemon, CLI e frontend. Os módulos públicos de Rust não devem ser classificados como mortos apenas pela ausência de consumidores internos.

`web/src/marketplace.tsx` tem 743 linhas e `extensions/oauth.rs` tem 561. São candidatos a uma análise posterior de responsabilidades; o tamanho, isoladamente, não justifica refatoração. Diversos componentes de UI concentram funções e JSX em linhas extensas, dificultando revisar os caminhos de estado, como o achado 2.

Não foram confirmados arquivos mortos, ciclos de dependência ou grupos de duplicação nesta etapa.

## Verificação executada

- `cargo test --offline --workspace --locked`: 78 testes passaram; 1 ignorado.
- `bun run --cwd web typecheck`: passou.
- `bun test --cwd web`: 5 testes passaram.
- `cargo fmt --all --check`: passou.

Não foram executados Clippy, build release, testes de navegador ou chamadas a provedores comerciais nesta etapa. Os testes existentes passarem não invalida os caminhos identificados por inspeção.

## Próximo passo proposto

Investigar e corrigir o achado 1 em um passo específico, com teste de regressão usando credenciais fictícias e sem modificar as funcionalidades em andamento. Aguardar a revisão do usuário antes de implementar.

## Correções após autorização

O usuário autorizou a implementação de todas as melhorias do diagnóstico. Os três achados acima foram tratados; as referências e resultados anteriores representam a análise inicial.

### Credenciais

Adicionado `crates/wave-core/src/redaction.rs`, com uma política comum construída a partir dos dois tiers, dos agentes personalizados e das variáveis sensíveis reconhecidas anteriormente. Valores sobrepostos são tratados do maior para o menor, e strings dentro de JSON são ocultadas antes da serialização.

O engine aplica a política a resumos, eventos, evidências e motivos de interrupção. Segredos das extensões resolvidas são incorporados durante a execução. A API utiliza a mesma política em arquivos, diffs, terminal, snapshot, detalhes de tarefas e erros. Escritas de arquivos e comandos contendo credenciais configuradas são rejeitados antes da persistência. Erros OAuth são tratados antes do escape HTML.

Mantido o limite anterior de pelo menos quatro bytes para valores ocultados. Isso não substitui a orientação de passar credenciais por variáveis de ambiente. Não houve inspeção de credenciais reais nem migração ou exclusão de históricos existentes.

### Editor

Em `web/src/workspace.tsx`, exibição e gravação usam o mesmo conteúdo atual. O rascunho é limpo após salvar, Descartar preserva a versão salva, e os controles de edição ficam indisponíveis durante uma gravação.

Regressão reproduzida e validada no Dia, após executar `zsh -ic dia-debug`, em um repositório temporário:

| Versão    | Conteúdo exibido após descartar | Conteúdo gravado ao salvar novamente |
| --------- | ------------------------------- | ------------------------------------ |
| Antes     | `saved content`                 | `original content`                   |
| Corrigida | `saved content`                 | `saved content`                      |

A sequência foi editar → salvar → editar outro conteúdo → descartar → editar → salvar sem digitar. O script está em `.audits/editor-regression.js` e recusa projetos fora do diretório temporário de revisão. Não integra a suíte Bun; foi executado pelo MCP do Dia. A instância temporária e a aba de teste foram encerradas.

### Persistência de atividades

`persist_update` passou a retornar `Result`. Falhas do SQLite atravessam o processamento do stream ACP, encerram a operação e encaminham a tarefa para `NeedsYou`, em vez de permitir uma conclusão sem histórico. Quando o banco continua disponível, o motivo é registrado no estado da tarefa; se o próprio banco estiver indisponível, o erro é retornado para o chamador.

O teste usa um SQLite real com um trigger que rejeita atividades. Cobre mensagens, chamadas de ferramentas e atualizações de chamadas; verifica o estado `NeedsYou`, o motivo da falha e a ausência de verificação posterior.

### Validação final

- `cargo test --offline --workspace --locked`: 83 passaram; 1 ignorado.
- `cargo clippy --offline --workspace --all-targets --all-features --locked -- -D warnings`: passou.
- `cargo build --offline --workspace --release --locked`: passou.
- `python3 scripts/smoke.py`: passou, cobrindo CLI release, branch, worktree, evidências, roteamento, orçamento e daemon stdio.
- `bun run --cwd web typecheck`: passou.
- `bun test --cwd web`: 5 passaram.
- `bun run --cwd web build`: passou; assets embarcados atualizados.
- `cargo fmt --all --check` e `git diff --check`: passaram.
- Dia: regressão do editor falhou antes e passou depois da correção.

Testes de credenciais usam somente valores fictícios, em subprocessos isolados, sem alterar o ambiente global dos testes. Reproduzem a falha antes da correção e cobrem tiers, agentes personalizados, arquivos, bloqueio de escrita, terminal, diff, snapshot, detalhes, erros e valores sobrepostos. Não foram feitas chamadas a agentes comerciais.

A análise continua limitada ao escopo inicial. Não há evidência suficiente nesta etapa para remover código público ou refatorar marketplace e OAuth apenas pelo tamanho dos arquivos.
