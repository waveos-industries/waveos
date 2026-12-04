# WaveOS

Controlador local de agentes em Rust, baseado funcionalmente no CompozyOS e nas mudanças de `docs/proposta.md`. O código em `../compozy` foi usado somente para leitura.

Esta implementação cobre o ciclo de tarefas descrito na proposta: planejamento, contexto por referências, roteamento, execução, orçamento, verificação, aprovação e entrega para revisão. Não representa uma migração integral de todos os recursos e integrações do repositório CompozyOS.

## Interface gráfica

Na raiz do repositório, compile e abra o aplicativo:

```sh
cargo build --workspace --release --locked
./target/release/wave ui --open
```

Acesse `http://127.0.0.1:4321`. O comando inicia a interface e o backend Rust no mesmo processo. Os arquivos React/CSS já estão embutidos no binário; Bun e Node não são necessários para usar o aplicativo compilado.

A interface tem dock, abas persistidas, divisão de painéis, busca por comandos e tarefas, temas claro/escuro, visão geral, sessões em kanban/lista, conversa e atividade dos agentes, contexto e evidências, criação/edição/aprovação/cancelamento de tarefas, agentes padrão e perfis personalizados, automações, workspaces, explorador e editor de arquivos, diff, terminal de comandos, consumo e configurações. Os controles operam sobre o estado real no SQLite.

Use os modelos prontos de adaptadores ACP de Codex e Claude Code na configuração de um agente, ou informe seu próprio comando. Eles usam os mesmos pacotes de adaptador referenciados pelo CompozyOS e podem ser baixados por npx na execução. A CLI nativa precisa estar instalada e autenticada. Não é necessário informar credenciais na interface. O modo de orçamento estrito continua recusando ACP até ser explicitamente desativado nas configurações.

Para trabalhar em outro repositório, inicie uma instância apontando para ele. Projetos sem configuração são inicializados pelo comando:

```sh
/caminho/waveos/target/release/wave --root /caminho/do/projeto ui --port 4322 --open
```

O terminal executa comandos shell com timeout, interrupção e histórico local; não é um emulador PTY interativo. O editor recusa arquivos privados e bloqueia escrita concorrente com o agente do workspace. O arquivamento de tarefas preserva arquivos, evidências e contabilidade e pode ser desfeito.

As automações usam uma tarefa como modelo, intervalo, limite de execuções e reserva financeira. Só executam enquanto `wave ui` estiver ativo. Cada repetição recebe uma tarefa própria, com evidências e orçamento. Não iniciar por falta de capacidade devolve a reserva da automação.

A interface é web local. Empacotamento desktop nativo, marketplace de extensões, integrações corporativas e gerenciamento de múltiplos desktops/projetos em um único processo do CompozyOS não foram portados. Não há alegação de paridade integral com o repositório de referência.

Para desenvolver a interface:

```sh
cd web
bun install --frozen-lockfile --ignore-scripts
bun run typecheck
bun test
bun run build
cd ..
cargo build --workspace --release --locked
```

O build usa React 19 e React Compiler e grava os assets embutidos em `crates/wave-daemon/assets`. Recompile o Rust após modificar esses assets. `pnpm dev` na raiz inicia a versão de desenvolvimento em `127.0.0.1:4321`.

## Executar

Requisitos: Rust 1.89 ou superior, Cargo, Git e macOS ou Linux. Python 3 é usado exclusivamente pelos agentes de teste. As versões resolvidas estão em `Cargo.lock`.

```sh
cargo build --workspace --locked
./target/debug/wave --help
./target/debug/wave --version
```

No repositório em que os agentes trabalharão:

```sh
/caminho/waveos/target/debug/wave init
/caminho/waveos/target/debug/wave task add "Implementar o comportamento descrito" --id TASK-1 --verify '["cargo","test","comportamento"]' --context src/lib.rs
/caminho/waveos/target/debug/wave task show TASK-1 --context
/caminho/waveos/target/debug/wave task run TASK-1
/caminho/waveos/target/debug/wave status
```

Configure um executor antes de `task run`. A configuração inicial não dispara chamadas pagas. `--root /caminho/repo` permite executar a CLI de outro diretório.

## Executores e roteamento

Os tiers `fast` e `deep` têm configurações independentes em `waveos.toml`. As regras conservadoras encaminham implementação e investigação para `deep`; status, resumo e formatação podem usar `fast`. Tarefas desconhecidas usam `deep`. `--tier fast|deep` sobrescreve a decisão.

O transporte `openai` usa um endpoint compatível com Chat Completions, resposta JSON, `max_tokens` e contagem de uso. Configure `name`, `endpoint`, preços e `max_output_tokens`. O endpoint completo deve terminar na rota de completions do seu provedor. Os preços são microdólares por milhão de tokens; 1 USD equivale a 1.000.000 de microdólares. Credenciais são lidas pela variável indicada em `api_key_env`, nunca pelo TOML. Defina essa variável pelo seu gerenciador de segredos ou ambiente da sessão.

```sh
wave config set models.deep.transport openai
wave config set models.deep.name 'modelo-disponivel-no-seu-provedor'
wave config set models.deep.endpoint 'https://seu-provedor.example/v1/chat/completions'
wave config set models.deep.max_output_tokens 2048
```

Configure os preços reais antes de executar. Preços zerados são recusados. Não há preços nem modelos comerciais presumidos. Esse transporte recebe os arquivos selecionados em `--context` e devolve arquivos completos em JSON; não oferece um loop geral de ferramentas. Escritas fora do workspace, em caminhos protegidos ou através de symlinks são recusadas. A aplicação faz pré-validação do conjunto de caminhos e restaura arquivos anteriores caso uma escrita falhe; ela não é uma transação atômica contra desligamento abrupto do sistema.

O transporte `acp` inicia o comando configurado, negocia ACP v1, cria uma sessão, seleciona o modelo quando o agente anuncia essa capacidade e envia o prompt. Use um agente ou adaptador que efetivamente implemente ACP; uma CLI arbitrária não passa a suportar o protocolo por receber uma flag. A autenticação do agente deve estar preparada no ambiente. Pedidos de permissão levam a tarefa a `NeedsYou`; a aprovação identifica a ação e o workspace por hash e vale uma vez.

```sh
wave config set models.deep.transport acp
wave config set models.deep.command '["/caminho/absoluto/do/agente-acp"]'
```

ACP não oferece uma garantia universal de teto financeiro por chamada. Com `policy.strict_budget = true`, esse transporte é recusado. Para usá-lo, aceite explicitamente a contabilidade consultiva:

```sh
wave config set policy.strict_budget false
```

O consumo ACP fica identificado como indisponível; não é apresentado como gasto zero medido. Nesse modo, limites financeiros e de tokens não podem ser garantidos pelo WaveOS. Timeout e limite de tentativas continuam aplicados.

## Orçamento e evidências

O executor HTTP reserva no SQLite uma estimativa conservadora de input por bytes mais margem e o máximo de output antes de enviar a chamada. A reserva é atômica por tarefa e inclui tokens e custo. A garantia depende de preços corretos e de um provedor que respeite o limite de saída e informe o uso completo. Uso desconhecido após envio retém a reserva como gasto conservador. Erros de requisição conhecidos liberam a reserva; respostas incompletas com uso conhecido registram esse uso. Divergências do provedor interrompem a tarefa para revisão.

`wave budget` informa consumo registrado e limites; não inventa economia percentual sem uma linha de base medida.

Cada tarefa precisa de um comando de verificação em formato argv. Não existe execução implícita em shell; para isso é necessário fornecer explicitamente `sh -c`. Por padrão, a verificação deve falhar antes da implementação e passar depois. Para documentação ou uma refatoração que preserve os testes, configure conscientemente `policy.require_red = false`.

O portão registra comando, diretório, código de saída, output limitado e SHA-256 dos arquivos do repositório. Se a própria verificação alterar esses arquivos, a tarefa exige revisão. Artefatos de build devem estar no `.gitignore` do projeto. Um teste com saída zero não substitui critérios de aceite e revisão do código.

Há no máximo três tentativas por ciclo de aprovação, configuráveis. Falhas, timeout, contexto ausente, orçamento insuficiente e permissões vão para `NeedsYou`. `approve` reabre um ciclo; orçamento só aumenta mediante `--extra-micros` ou `--extra-tokens` explícitos.

```sh
wave task events TASK-1
wave approve TASK-1
wave approve TASK-1 --permission HASH_EXIBIDO
wave approve TASK-1 --extra-micros 500000 --extra-tokens 10000
wave task run TASK-1
```

## Planejamento e contexto

`wave plan "objetivo"` usa o tier `deep` via HTTP e contabiliza o planejamento como uma tarefa própria. Também é possível importar `examples/plan.json` com `wave plan --from arquivo.json`, sem chamada LLM. O plano precisa de PRD, especificação, comandos de verificação e grafo acíclico de dependências. Um plano existente deve ser preservado ou arquivado antes de importar outro.

As tarefas de um plano entram em `NeedsYou` para revisão dos comandos antes da primeira execução. Planos gerados pelo modelo não podem selecionar arquivos locais; adicione arquivos revisados com `task set --context`.

```sh
wave plan --from examples/plan.json
wave task show TASK-101
wave task set TASK-101 --context src/lib.rs
wave approve TASK-101
wave task run TASK-101
```

O fatiamento inicial é determinístico, sem embeddings ou RAG: usa `<!-- section: nome -->` em `.waveos/spec.md`, preserva o preâmbulo e inclui somente seções referenciadas. `AGENTS.md` da raiz é incluído integralmente. Arquivos explicitamente selecionados são relidos do workspace em cada tentativa. Contexto obrigatório que exceda o limite causa parada, sem truncamento silencioso.

SQLite é a fonte de verdade. `.waveos/tasks/_tasks.md` e `.waveos/memory/*.md` são projeções regeneráveis. A memória usa resumos já produzidos e evidências persistidas; atualizações mecânicas não gastam uma chamada adicional de modelo.

## Workspaces

`branch` executa no checkout atual com um lock exclusivo. Não há stash automático. `worktree` cria `.waveos/worktrees/TASK-ID` na branch `waveos/TASK-ID` e exige um `HEAD` inicial. Worktrees isolam arquivos; não isolam rede, portas, bancos ou credenciais do processo. Comandos e agentes configurados são executores locais de confiança, não um sandbox de código hostil.

```sh
wave task run TASK-1 --mode worktree
```

Uma tarefa dependente exige a predecessora em `Done`. Se os workspaces forem diferentes, o trabalho anterior precisa estar commitado e integrado ao workspace seguinte. Caso contrário, o WaveOS pede intervenção. Não há merge, commit ou publicação automáticos. As worktrees são preservadas para revisão; não são removidas automaticamente.

## Daemon e board

```sh
cargo build --workspace --locked
wave daemon start
wave task run TASK-1 --daemon
wave daemon status
wave task cancel TASK-1
wave daemon stop
wave board
wave board --once
```

O daemon usa `.waveos/daemon.sock`, com permissões de acesso do usuário. Oito execuções simultâneas deixam capacidade para consultas e controle. O board é uma TUI ANSI com atualização periódica; `q` seguido de Enter encerra. Sem terminal interativo ou com `--once`, imprime um snapshot.

Ambientes que proíbem sockets podem usar o daemon em stdio:

```sh
printf '%s\n' '{"method":"ping"}' '{"method":"status"}' '{"method":"shutdown"}' | ./target/debug/wave-daemon --root /caminho/repo --stdio
```

Cada linha é uma requisição JSON; as operações incluem `ping`, `status`, `events`, `run`, `approve`, `cancel`, `recover` e `shutdown`. Em stdio, as requisições são sequenciais e `run` responde após terminar. `wave daemon start` e `--daemon` usam Unix socket e exigem essa permissão no ambiente.

Após uma interrupção, `wave recover` encaminha execuções abandonadas para `NeedsYou`; o daemon também faz isso ao iniciar. Cancelamentos e encerramentos normais eliminam o grupo de subprocessos. Depois de encerramento forçado do processo hospedeiro ou do sistema, revise processos externos e workspaces antes de autorizar a retomada.

## Verificar

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --release --locked
```

Quando as dependências estiverem em cache, acrescente `--offline`. O teste real de Unix socket está separado porque o ambiente de implementação bloqueia `bind`; em um ambiente que permita sockets, execute também:

```sh
cargo test -p wave-daemon --test ipc -- --ignored
```

O teste stdio usa o binário real. Os testes ACP usam agentes locais determinísticos, sem credenciais nem cobrança. Integrações com modelos comerciais exigem validação adicional com os agentes e provedores escolhidos.

## Organização e diferenças de stack

`wave-core` concentra políticas e execução; `wave-acp` implementa o cliente JSON-RPC; `wave-daemon` fornece controle local; `wave-cli` oferece o binário `wave` e o board. São utilizados Tokio, Serde, TOML, SQLx/SQLite, Reqwest e SHA-256. O workspace proíbe código unsafe próprio e unwrap/expect em produção.

A rede bloqueada impediu baixar Clap, Ratatui e Crossterm nesta sessão. A CLI e o board usam implementações locais sobre os módulos padrão; SQLx é a alternativa de SQLite já prevista na proposta. A interface web local usa Axum e SSE. RAG, integrações corporativas e o empacotamento desktop completo do CompozyOS continuam fora desta versão.
