# WaveOS: Arquitetura e Proposta de Sistema Operacional de Agentes

> O **WaveOS** é uma reimplementação do **CompozyOS** no ecossistema **Rust**, preservando sua base funcional e incorporando as mudanças de roteamento, contexto, orçamento e workspace descritas neste documento.

### Base de implementação e escopo das mudanças

O código local em `<workspace>/compozy` é a referência funcional e técnica para a reimplementação. O comportamento existente deve ser consultado antes de definir novos contratos ou redesenhar componentes. As referências a Go descrevem a implementação de origem; o WaveOS será implementado em Rust.

* **Base preservada:** controle de sessões de agentes, daemon local, integração via ACP, persistência SQLite, gestão de workspaces, aprovações e painel *Needs You*. Os contratos e detalhes serão levantados no CompozyOS durante a implementação.
* **Mudanças propostas:** roteamento de modelos por tipo de tarefa, fatiamento de contexto, limites preventivos de orçamento, compactação de outputs e opção de execução direta na branch local. Os gates de evidência descritos nesta nota também deverão ser comparados com o comportamento existente para identificar os ajustes necessários.
* **Referência complementar:** as ideias atribuídas ao G4OS orientam as mudanças descritas, sem substituir o CompozyOS como base funcional.
* **Diretório de destino:** `<workspace>/waveos`, a ser criado quando começar a implementação. O repositório CompozyOS permanece como referência.

As seções seguintes descrevem a proposta de destino. Quando houver divergência com o CompozyOS, ela deverá ser identificada como mudança explícita, e não assumida como comportamento já existente.

---

## 1. Visão Geral e Posicionamento

O **WaveOS** surge para resolver os dois maiores atritos do ecossistema atual de desenvolvimento com agentes de IA:

1. **O caos operacional de múltiplos agentes** (terminais perdidos, concorrência no mesmo repositório, falta de visibilidade de bloqueios).
2. **O custo excessivo e desperdício de tokens** gerado por re-leituras desnecessárias de contexto e uso indiscriminado de modelos de topo para tarefas mecânicas.

### A Fusão Estratégica:
* **Herança do CompozyOS:** Daemon local em Go, estado em SQLite, controle fino via protocolo ACP (*Agent Client Protocol*), isolamento de execução em Git Worktrees, verificação baseada em evidências reais (TDD/testes) e coluna de decisão humana (*Needs you*).
* **Herança do G4OS:** Roteador inteligente de modelos por custo-benefício (*Smart Model Router*), governança com tetos de orçamento (*Token Budgeting*), recuperação semântica de contexto (*Semantic Context / RAG*) em vez de dumping integral de arquivos, e integração com ferramentas do dia a dia.

---

## 2. Pilares de Arquitetura

```mermaid
flowchart TD
    subgraph Entrada & Governança
        Human["Usuário / Desenvolvedor"]
        BudgetEngine["Token Budget & Policy Guard<br/>(Teto financeiro e de iterações)"]
    end

    subgraph WaveOS Control Plane [WaveOS Daemon]
        Router["Dynamic Model Router<br/>(Classificador de complexidade de tarefa)"]
        WorkspaceMgr["Workspace Engine<br/>(Modo Worktree isolado OU Branch local direta)"]
        ContextIndexer["Semantic Context Engine<br/>(Fatiamento inteligente sem re-leitura bruta)"]
    end

    subgraph Execução Especializada
        FastTier["Tier Rápido / Baixo Custo<br/>(Flash / Haiku / Mini)<br/>• Resumos e memórias<br/>• Atualização de status e checklists<br/>• Formatação e checagens simples"]
        DeepTier["Tier Especialista / Alto Raciocínio<br/>(Claude Sonnet/Opus, Pro, O3)<br/>• Arquitetura e design de código<br/>• Resolução de bugs complexos<br/>• Refatoração e reviews profundos"]
    end

    subgraph Verificação & Handoff
        EvidenceGate["Evidence & Test Gate<br/>(Execução de testes locais)"]
        NeedsYou["Painel 'Needs You'<br/>(Aprovação humana apenas em decisões críticas)"]
    end

    Human --> BudgetEngine --> WaveOS Control Plane
    Router -->|Tarefa simples / mecânica| FastTier
    Router -->|Tarefa complexa / arquitetura| DeepTier
    ContextIndexer --> Router
    FastTier --> WorkspaceMgr
    DeepTier --> WorkspaceMgr
    WorkspaceMgr --> EvidenceGate
    EvidenceGate -->|Bloqueio / Incerteza| NeedsYou
```

---

## 3. Resolvendo o Problema de Tokens do Compozy

| Problema no Compozy | Solução Implementada no WaveOS | Economia Estimada |
| :--- | :--- | :--- |
| **Grounding repetitivo:** Toda subtask lê `_techspec.md`, todos os ADRs e `_tasks.md` inteiros do zero. | **Semantic Task Slicing:** O agente recebe apenas os trechos da especificação e os ADRs diretamente citados ou relacionados àquela tarefa específica. | ~60% a 75% menos tokens de input |
| **Modelo único para tudo:** Tarefas triviais (marcar checkbox em markdown, atualizar memória, git status) usam o modelo principal (ex: Opus/Sonnet). | **Dynamic Model Router:** Subtarefas de documentação, marcação de tarefas concluídas e checagens sintáticas rodam em modelos econômicos (Flash/Haiku). | ~80% de redução no custo dessas tarefas |
| **Loops de correção infinitos:** O agente fica tentando corrigir testes repetidamente acumulando histórico longo. | **Hard Budget Cap (G4OS):** Limite configurável de tentativas (ex: máx. 3 iterações) e teto financeiro (ex: máx. $0,80 por subtarefa). Atingido o teto, escala para o painel *Needs You*. | Elimina desperdício por desvios (*loop drift*) |
| **Acúmulo de logs e outputs no transcript:** Saídas de terminal extensas inflacionam o contexto a cada turno. | **Output Pruning & Compaction Ativa:** Filtros automáticos truncam stack traces repetidos e mantêm apenas as linhas relevantes do erro. | ~40% menos tokens de histórico |

---

## 4. Fluxo de Desenvolvimento no WaveOS

1. **Especificação Ágil**:
   - O desenvolvedor define o objetivo. O WaveOS estrutura o PRD e decompõe em tarefas com dependências mapeadas.
2. **Despacho com Roteamento e Modo de Workspace Flexível**:
   - O desenvolvedor escolhe como quer trabalhar:
     - **Modo Worktree (Padrão para agentes paralelos):** Cria um checkout isolado para a tarefa sem interferir no diretório de trabalho principal.
     - **Modo Branch Local (Opcional):** Executa as alterações diretamente na branch de trabalho atual do repositório local, sem criar pastas extras de worktree.
   - O Router seleciona o modelo adequado (Fast Tier ou Deep Tier) para o tipo da subtarefa.
3. **Execução Focada**:
   - O agente opera com contexto cirúrgico. Conforme avança, a memória compartilhada é atualizada por um worker de baixo custo.
4. **Portão de Evidências**:
   - O trabalho só é considerado pronto quando testes e comandos de validação passam sem erros.
5. **Decisão Humana Somente no Essencial**:
   - Se houver conflito de requisitos ou ferramentas sensíveis forem acionadas, a tarefa sobe para *Needs You*. Caso contrário, segue até o branch final de entrega.

---

## 5. Roteiro de Implementação (Roadmap)

### Fase 1: Proof of Concept (PoC) do Dynamic Model Router
* **Objetivo:** Criar um mecanismo leve (CLI/módulo) capaz de classificar o tipo de tarefa/prompt antes do envio e despachar para o modelo adequado:
  - **Fast Tier (ex: Gemini Flash / Claude Haiku):** Tarefas de documentação, atualização de status/checkboxes, lint, formatação, extração de checklist, resumo de memória.
  - **Deep Tier (ex: Claude Sonnet/Opus / GPT-4o / Pro):** Implementação de lógica de negócio, refatoração de código, arquitetura, debugging complexo.
* **Critério de Aceite:** O router recebe um comando/tarefa, classifica com zero overhead de latência e gera a chamada correta para a API/CLI do modelo correspondente com controle de custo por token.

### Fase 2: Semantic Context Slicer (Filtro de Contexto)
* **Objetivo:** Criar o extrator de contexto que evita injetar o documento de especificação inteiro (`_techspec.md`) e todos os ADRs repetidamente.
* **Critério de Aceite:** Injetar apenas o slice relevante para a tarefa solicitada.

### Fase 3: Workspace Engine (Worktree Opcional vs. Branch Local) & Evidence Gate
* **Objetivo:** Implementar o gerenciador de workspace com suporte aos dois modos (Worktree isolado ou branch local direta) e gates de validação com notificação "Needs You".

---

## 6. Especificação Técnica dos Módulos Principais

### 6.1 Ambiente de Desenvolvimento e Escolha de Tecnologia
* **Diretório Local do Projeto:** `<workspace>/waveos` (organização de destino a ser definida no Git).
* **Linguagem Principal:** **Rust** (Edition 2024 / 1.85+).
  - **Motivos da escolha:**
    - Consumo ultrabaixo de memória RAM em repouso (~15MB a 35MB contra 80MB-200MB de Go/Node) para um daemon *always-on*.
    - Garantia de segurança de memória e ausência de *data races* em concorrência de múltiplos agentes.
    - Modelagem perfeita da máquina de estados com enums algébricos e pattern matching exaustivo.
    - Roteamento e parsing de contexto na ordem de microsegundos, sem pausas de Garbage Collector.
* **Stack de Crates Rust:**
  - Runtime assíncrono: `tokio` (com `tokio::process` para controle fino de subprocessos dos agentes).
  - CLI & Argumentos: `clap` (derive).
  - TUI (Terminal Board / Kanban): `ratatui` + `crossterm`.
  - Banco de Dados Local: `sqlx` ou `rusqlite` (SQLite embutido para histórico de eventos e sessões).
  - Servidor Local / IPC: `axum` (HTTP/SSE local) + Unix Domain Sockets (`tokio::net::UnixListener`).
  - Serialização: `serde` + `serde_json`.
  - Git & Worktrees: Invocação controlada de comandos Git nativos via `tokio::process::Command` ou `git2`.

### 6.2 Especificação: Dynamic Model Router
O roteador intercepta todas as requisições de prompt e ferramentas antes de chamar qualquer LLM.

#### Matriz de Roteamento Heurístico:
| Tipo de Tarefa | Indicadores no Prompt / Contexto | Tier Selecionado | Modelos Recomendados |
| :--- | :--- | :--- | :--- |
| **Documentação & Status** | `update _tasks.md`, `check checkboxes`, `write summary`, `compact memory` | **Fast Tier** | Gemini Flash, Claude 3.5 Haiku, GPT-4o-mini |
| **Linting & Formatação** | `oxlint`, `eslint`, `gofmt`, `prettier`, correções de espaçamento/imports | **Fast Tier** | Gemini Flash, Claude 3.5 Haiku |
| **Extração de Checklist** | `extract acceptance criteria`, `build execution checklist` | **Fast Tier** | Gemini Flash, GPT-4o-mini |
| **Implementação de Código** | `implement feature`, `write function`, `refactor module`, `add endpoint` | **Deep Tier** | Claude 3.7 Sonnet / Opus, GPT-4o, Gemini Pro |
| **Investigação & Debugging** | `test failed`, `stack trace`, `debug concurrency`, `investigate panic` | **Deep Tier** | Claude 3.7 Sonnet / Opus, O3-mini, Gemini Pro |
| **Auditoria de Arquitetura** | `review PRD`, `validate ADR`, `system design review` | **Deep Tier** | Claude 3.7 Sonnet / Opus |

#### Contrato de Decisão (JSON):
```json
{
  "task_id": "TASK-102",
  "tier": "fast_tier",
  "selected_model": "gemini-2.5-flash",
  "reason": "Task matches documentation and memory update heuristics",
  "token_budget_limit": 15000,
  "cost_ceiling_usd": 0.05
}
```

### 6.3 Especificação: Semantic Context Slicer
Elimina o problema de enviar a especificação técnica inteira repetidamente.

* **Estratégia de Fatiamento (Slicing):**
  1. O arquivo mestre `_tasks.md` associa cada tarefa a blocos específicos do `_techspec.md` via tags ou âncoras (ex: `<!-- section: auth_service -->`).
  2. O extrator localiza apenas os ADRs explicitamente listados nos metadados da tarefa (ex: `Relevant ADRs: ADR-002, ADR-005`).
  3. Ao invés de um prompt de 45.000 tokens com toda a documentação, o agente recebe um *Task Context Pack* sintetizado de ~4.000 tokens com o código relevante e as decisões específicas.

### 6.4 Especificação: Workspace Engine (Worktree vs. Branch Direta)
O motor permite alternância simples via configuração global ou flag por comando:

* **Configuração (`waveos.toml`):**
  ```toml
  [workspace]
  default_mode = "branch" # Opções: "branch" (direto na branch de trabalho) ou "worktree" (isolado)
  auto_stash_dirty = true
  worktree_prefix = ".waveos/worktrees/"
  ```
* **Comportamento em Modo `branch`:** Trabalha diretamente no diretório raiz do repositório, ideal para desenvolvedores que preferem inspecionar o código em tempo real no seu editor sem gerenciar múltiplas pastas.
* **Comportamento em Modo `worktree`:** Cria um clone leve via `git worktree add`, garantindo isolamento total quando múltiplos agentes rodam em paralelo.

### 6.5 Governança de Custos e Guardrails (Token Budgeting)
* **Teto por Subtarefa:** Cada tarefa possui um orçamento configurável em dólares ou tokens (ex: máx. $0,50).
* **Detecção de Estagnação (Stall/Loop Drift):** Se a mesma verificação falhar 3 vezes consecutivas, a execução é interrompida imediatamente.
* **Ação ao atingir o limite:** A tarefa é congelada e transferida para a fila **"Needs You"**, solicitando intervenção ou aprovação de crédito extra por parte do usuário.

---

## 7. Interface de Linha de Comando (CLI do WaveOS)

A CLI (`wave`) é o ponto de contato diário do desenvolvedor com o sistema. Ela opera tanto de forma interativa quanto acoplada a automações e IDEs.

```bash
# Inicialização e Configuração
wave init                                # Configura o repositório atual para uso com o WaveOS
wave config set workspace.mode branch    # Define modo direto (branch) ou worktree como padrão

# Gestão de Especificações e Tarefas
wave plan "Criar autenticação OAuth2 com Google" # Dispara o planejamento ágil (PRD + Slices)
wave task list                           # Lista tarefas com status, tier atribuído e estimativa de custo
wave task show TASK-101                  # Exibe o contexto fatiado (Slice) e critérios de aceite da tarefa

# Execução Controlada
wave task run TASK-101                   # Executa no modo padrão configurado (branch ou worktree)
wave task run TASK-101 --mode=branch     # Força execução direta na branch atual de trabalho
wave task run TASK-101 --mode=worktree   # Força criação de checkout isolado em worktree
wave task run TASK-101 --tier=deep       # Sobrescreve o roteador automático para um tier específico

# Monitoramento, Custos e Governança
wave board                               # Abre o painel TUI (Terminal UI) ou web com colunas kanban
wave status                              # Exibe tarefas em andamento, concluídas e itens em "Needs You"
wave budget                              # Relatório de consumo financeiro, tokens gastos e economia gerada
wave approve TASK-101                    # Aprova a ação pendente na coluna "Needs You"
```

---

## 8. Ciclo de Vida da Tarefa (Lifecycle State Machine)

Toda tarefa gerenciada pelo WaveOS transita por estados bem definidos para garantir previsibilidade:

```mermaid
stateDiagram-v2
    [*] --> Planned: Tarefa gerada a partir do PRD
    Planned --> Slicing: Extrator seleciona contexto relevante
    Slicing --> Routing: Dynamic Router escolhe Fast ou Deep Tier
    Routing --> InProgress: Inicia execução no modo escolhido (Branch ou Worktree)
    InProgress --> Verifying: Execução concluída, roda testes e verificações

    Verifying --> Done: Testes passaram com evidências limpas
    Verifying --> InProgress: Falha tratável (dentro do limite de 3 iterações)
    Verifying --> NeedsYou: Falha persistente, conflito ou teto de custo atingido

    NeedsYou --> InProgress: Usuário ajustou ou autorizou continuidade
    NeedsYou --> Canceled: Usuário cancelou ou rejeitou a tarefa
    Done --> [*]
    Canceled --> [*]
```

### Explicação dos Estados:
1. **Planned:** A tarefa existe em `.waveos/tasks/_tasks.md` com critérios claros de aceite.
2. **Slicing:** O *Semantic Context Slicer* extrai apenas os trechos da especificação e ADRs vinculados.
3. **Routing:** O *Dynamic Model Router* decide qual tier de modelo rodará a tarefa.
4. **InProgress:** O agente faz alterações de código de forma focada no workspace (branch ou worktree).
5. **Verifying:** O *Evidence Gate* executa comandos de teste de forma autônoma.
6. **Needs You:** Ponto de parada de segurança. O agente nunca toma decisões destrutivas ou gasta além do orçamento sem confirmação humana.
7. **Done:** Alterações validadas, memória de workflow atualizada e commit pronto para revisão.

---

## 9. Sistema de Verificação e Evidências (Evidence Gate)

Para evitar que agentes declarem falsas conclusões ou que tarefas sejam marcadas como finalizadas com regressões:

1. **Sinal Pré-Alteração:** Antes de mexer no código, o WaveOS executa o teste associado para comprovar que o teste falha (ou que o recurso ainda não existe).
2. **Sinal Pós-Alteração:** Após o término do código, o teste é reexecutado na mesma suite. O status só transita para `Done` se o código de saída for `0` (sucesso).
3. **Zero Alucinação de Sucesso:** É proibido marcar tarefas como concluídas com base apenas em texto descritivo do agente; a evidência de execução real é armazenada na base SQLite local.

---

## 10. Estrutura de Diretórios Planejada para o Repositório Local (Cargo Workspace)

Quando iniciarmos o desenvolvimento em `<workspace>/waveos`, a estrutura inicial sugerida será um Cargo Workspace modular:

```text
<workspace>/waveos/
├── Cargo.toml                    # Configuração de Cargo Workspace
├── Cargo.lock
├── configs/
│   └── waveos.example.toml       # Arquivo de configuração de exemplo
├── crates/
│   ├── wave-cli/                 # Binário CLI e TUI (`wave`)
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── main.rs
│   │       ├── commands/         # init, plan, task, board, budget, approve
│   │       └── tui/              # Interface de terminal (Ratatui Kanban)
│   ├── wave-daemon/              # Daemon de background (servidor HTTP/UDS local)
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── main.rs
│   │       ├── server.rs         # Servidor Axum / SSE
│   │       └── scheduler.rs      # Gestão de agendamentos e automações
│   ├── wave-core/                # Núcleo da lógica de negócio e governança
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── router/           # Dynamic Model Router (Fast vs Deep Tier)
│   │       ├── slicer/           # Semantic Context Slicer (Fatiamento de PRDs e ADRs)
│   │       ├── workspace/        # Workspace Engine (Modo Branch Local e Worktrees)
│   │       ├── budget/           # Token Budgeting, contadores de custo e guardrails
│   │       ├── evidence/         # Evidence Gate e validação de testes locais
│   │       └── state/            # Persistência SQLite local e máquina de estados
│   └── wave-acp/                 # Implementação do protocolo ACP (JSON-RPC com os agentes)
│       ├── Cargo.toml
│       └── src/
│           ├── lib.rs
│           └── protocol.rs
├── docs/                         # Documentação técnica e manuais de uso
└── Makefile
```

---

## 11. Resumo Executivo das Vantagens Competitivas

| Dimensão | Desenvolvimento Tradicional com Agente | CompozyOS | G4OS | **WaveOS (Novo)** |
| :--- | :--- | :--- | :--- | :--- |
| **Ambiente de Trabalho** | Terminal único, suja o repo | Worktree obrigatório | Nuvem / Corporativo | **Flexível: Branch direta OU Worktree** |
| **Gasto com Modelos** | Alto (modelo caro para tudo) | Alto (sem roteador nativo de modelos) | Otimizado via motor O*NET | **Otimizado (Fast Tier vs. Deep Tier)** |
| **Injeção de Contexto** | Despejo manual ou gigante | Re-leitura de specs e ADRs inteiros | RAG corporativo | **Semantic Task Slicing cirúrgico** |
| **Governança de Custos** | Inexistente (surpresa na fatura) | Reativa (mede depois de gastar) | Limites por crédito/equipe | **Preventiva (Hard Budget Caps por tarefa)** |
| **Intervenção Humana** | Constante ou descontrolada | Painel Needs You eficiente | Fluxos de aprovação | **Painel Needs You + Evidências automáticas** |
