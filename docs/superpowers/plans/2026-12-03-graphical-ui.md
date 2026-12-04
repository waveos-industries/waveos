# Interface gráfica WaveOS

Objetivo: executar a experiência gráfica local no navegador com shell de sistema operacional baseado no CompozyOS e fluxos conectados ao Rust. Compozy somente leitura; sem remoto, commit ou push. Implementação completa autorizada sem pausas de revisão intermediária.

Arquitetura: React 19 e React Compiler para as telas; Axum para API, eventos e arquivos estáticos embutidos. O comando wave ui inicia em loopback e suporta abrir o navegador. Estado de negócio no SQLite existente, layout no navegador. Sem dados de demonstração na experiência normal.

Etapas: API testada sem sockets via Router::oneshot; shell com dock, abas e busca; dashboard e kanban; detalhe de sessão, contexto e evidências; configuração dos tiers; projetos/worktrees/arquivos/diff; terminal com execução e parada explícitas; planejamento; custo e configurações; compilação embutida, revisão e testes pelo Dia quando o ambiente permitir.

Validações: typecheck TypeScript, build React Compiler, testes de rotas e políticas, suíte Rust completa, fmt, clippy, release e navegação real. Permissões de host/Origin e header de mutação protegem o serviço local. Configuração não contém credenciais, somente nomes de variáveis de ambiente. Não declarar paridade com recursos ainda ausentes.

## Entrega local

Etapas implementadas, com source e assets em waveos. API e shell operacional, 55 testes Rust e 5 testes de frontend, TypeScript/build/Clippy/fmt/release verificados. Aprovação e testes manuais adicionais do usuário ficam para depois por instrução explícita. Nenhum remoto, commit ou push foi criado.

A revisão externa foi realizada por review_gui somente leitura. Correções aplicadas e verificadas. O runtime pode ser aberto por wave ui --open e os assets estão embutidos, sem dependência de Node para uso final. A navegação foi deixada em http://127.0.0.1:4321.

Diferenças conhecidas: não é um port integral do CompozyOS. Instância por projeto; sem marketplace ou empacotamento Electron; terminal de comandos com timeout, não PTY interativo. Esses limites não são apresentados como recursos disponíveis.

O processo de desenvolvimento aberto em 4321 foi preservado. A política de ferramentas recusou interrompê-lo automaticamente por exigir aprovação de sandbox desabilitada. Reiniciar o processo é necessário para carregar o último build. Isso não impede a compilação ou o uso dos binários atualizados após encerrar a instância antiga.
