# Verificação local do WaveOS

Data: 2026-12-03. Plataforma: macOS ARM64. Compilador: rustc 1.89.0. Dependências compiladas offline com Cargo.lock.

| Verificação | Resultado |
| --- | --- |
| cargo fmt --all --check | Aprovado |
| cargo clippy --offline --workspace --all-targets --all-features --locked -- -D warnings | Aprovado, sem avisos |
| cargo test --offline --workspace --locked | 44 testes aprovados; 1 teste de socket separado |
| cargo build --offline --workspace --release --locked | Aprovado |
| python3 scripts/smoke.py | Aprovado com os binários release |
| wave status no diretório do projeto inicializado | Aprovado |
| Provedor comercial / agente autenticado real | Não executado; requer configuração do usuário |
| Unix socket | Não validado neste sandbox; bind retorna Operation not permitted |

O smoke test cria um repositório temporário, executa um agente ACP determinístico via processo, valida uma tarefa na branch e outra em worktree, confere isolamento, evidências, roteamento, board, memória e contabilidade consultiva; também conversa com o daemon real via stdio. Nenhuma chamada paga é feita.

A revisão independente foi estática. Os problemas encontrados foram corrigidos com testes para cobrança duplicada, endpoints com userinfo, arquivos conflitantes, rollback quando criação de diretório falha, contexto do workspace, hashes com identificadores efêmeros e fingerprints sobre arquivos grandes. A suíte inclui limite de tentativas, recuperação concorrente e cancelamento de subprocessos.

A validação de socket pode ser executada em um ambiente com permissão usando cargo test -p wave-daemon --test ipc -- --ignored. Ela também está prevista no workflow local de CI, que ainda não foi publicado.

O Compozy foi consultado somente para leitura. O projeto WaveOS não possui remoto nem commits e não foi publicado. As comparações e percentuais da proposta são hipóteses originais; não representam medições desta implementação. Limitações e diferenças de stack estão no README.

## Interface gráfica — atualização

A interface local foi implementada em React 19 com React Compiler, embutida no binário Rust e servida por Axum em loopback. O comando de abertura é `wave ui --open` (porta padrão 4321).

Validações da atualização: 55 testes Rust aprovados, 5 testes Bun aprovados, TypeScript sem erros, frontend compilado com React Compiler, fmt, Clippy e build release. O teste legado de Unix socket continua separado. Os testes das rotas HTTP usam Router::oneshot sem bind.

A navegação inicial pelo Dia confirmou carregamento do shell, conexão SSE e criação de tarefa pelo formulário. Os testes de navegação restantes ficaram para o usuário, conforme solicitado. Não foram executados agentes comerciais nem consumidas credenciais de provedores.

A revisão independente identificou e motivou correções de shutdown SSE, exclusividade de escrita em worktree, proteção de arquivos privados no diff, atualização do conteúdo exibido após salvar e devolução da reserva de uma automação sem capacidade de iniciar. Testes cobrem esses caminhos do backend. Um teste adicional reproduziu a retenção de lock por handles duplicados; a liberação agora é explícita no Drop do guard.

O arquivamento preserva contabilidade, evidências e arquivos. A interface não publica commits ou pushes. Limitações de paridade com CompozyOS, terminal sem PTY e instância por projeto estão documentadas no README.
