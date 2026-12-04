import { useState } from 'react';
import { ArrowUpRight, ChevronRight, Code2, File, FileCode2, FolderGit2, GitBranch, GitCompareArrows, Plus, Save, Search, Square, Terminal as TerminalIcon } from 'lucide-react';
import { api, useResource } from './api';
import { Button, Empty, ErrorBox, Loading, PageHead } from './components';
import { activeStates } from './model';
import type { Snapshot, Task } from './types';

export function Worktrees({ data, openFiles, open }: { data: Snapshot; openFiles: (task?: Task) => void; open: (task: Task) => void }) {
  const worktrees = data.tasks.filter(task => task.workspace && task.mode === 'worktree');
  return <div className="page-content"><PageHead title="Workspaces" eyebrow="Isolamento de trabalho" /><p className="page-description">Acompanhe o checkout principal e as worktrees preservadas para revisão.</p><section className="panel workspace-card"><span className="workspace-icon"><FolderGit2 size={25} /></span><div className="grow"><h2>{data.project.name}</h2><p className="mono muted">{data.project.path}</p><span className="connection-pill configured"><i />Checkout principal</span></div><Button icon={Code2} onClick={() => openFiles()}>Explorar arquivos</Button></section><div className="section-title"><h2>Worktrees das tarefas</h2><span>{worktrees.length}</span></div>{worktrees.length ? <div className="workspace-grid">{worktrees.map(task => <section className="panel workspace-card" key={task.id}><span className="workspace-icon"><GitBranch size={22} /></span><div className="grow"><button className="text-link" onClick={() => open(task)}>{task.title}</button><p className="mono muted break">{task.workspace}</p><small>{activeStates.includes(task.state) ? 'Em uso' : 'Preservada para revisão'}</small></div><Button icon={GitCompareArrows} title="Ver arquivos e alterações" onClick={() => openFiles(task)} /></section>)}</div> : <Empty icon={GitBranch} title="Cada tarefa pode ter seu próprio espaço">Ao executar uma tarefa em modo worktree, o checkout isolado aparecerá aqui.</Empty>}<section className="info-panel"><GitBranch size={19} /><div><h3>Revise antes de integrar</h3><p>As worktrees isolam arquivos e são preservadas ao terminar. Commits, merges e remoções continuam sob seu controle.</p></div></section></div>;
}

export function Files({ data, task }: { data: Snapshot; task?: Task }) {
  const [selected, setSelected] = useState<string | null>(null); const [search, setSearch] = useState(''); const [mode, setMode] = useState<'files' | 'diff'>('files');
  const suffix = task ? `?task=${encodeURIComponent(task.id)}` : '';
  const { data: listing, error } = useResource<{ root: string; files: string[] }>(`files${suffix}`, 5000);
  return <div className="files-view"><aside className="file-tree"><header><FolderGit2 size={14} /><strong>{task ? task.title : data.project.name}</strong></header><label className="search-box"><Search size={14} /><input aria-label="Filtrar arquivos" placeholder="Filtrar arquivos…" value={search} onChange={event => setSearch(event.target.value)} /></label><div className="tree-scroll"><ErrorBox message={error} />{!listing && !error && <Loading />}{listing?.files.filter(path => path.toLowerCase().includes(search.toLowerCase())).map(path => <button key={path} className={selected === path && mode === 'files' ? 'selected' : ''} onClick={() => { setSelected(path); setMode('files'); }}><FileCode2 size={14} /><span>{path}</span></button>)}{listing && !listing.files.length && <p className="empty-table">Nenhum arquivo listado pelo Git.</p>}</div><button className={`tree-diff ${mode === 'diff' ? 'selected' : ''}`} onClick={() => setMode('diff')}><GitCompareArrows size={15} />Alterações do workspace</button></aside><div className="file-body">{mode === 'diff' ? <Diff task={task} /> : selected ? <Editor key={`${task?.id ?? 'root'}:${selected}`} path={selected} task={task} /> : <Empty icon={FileCode2} title="Seu código, no contexto certo">Selecione um arquivo para ler ou editar, ou revise as alterações do workspace.</Empty>}</div></div>;
}

function Diff({ task }: { task?: Task }) {
  const { data, error } = useResource<{ diff: string; truncated: boolean; exit_code: number }>(`diff${task ? `?task=${encodeURIComponent(task.id)}` : ''}`, 2500);
  return <><div className="file-toolbar"><GitCompareArrows size={15} /><span>Alterações em relação a HEAD</span></div><ErrorBox message={error} />{!data ? !error && <Loading /> : data.exit_code !== 0 ? <pre className="code-view">{data.diff}</pre> : data.diff ? <pre className="diff-view">{data.diff.split('\n').map((line, index) => <span className={line.startsWith('+') ? 'added' : line.startsWith('-') ? 'removed' : line.startsWith('@@') ? 'hunk' : ''} key={index}>{line}{'\n'}</span>)}</pre> : <Empty icon={GitCompareArrows} title="Nenhuma alteração rastreada">Arquivos novos ainda não rastreados podem ser inspecionados no explorador.</Empty>}{data?.truncated && <p className="error-box">O diff excede o limite de exibição.</p>}</>;
}
function Editor({ path, task }: { path: string; task?: Task }) {
  const { data, error } = useResource<{ path: string; content: string; redacted: boolean }>(`file?path=${encodeURIComponent(path)}${task ? `&task=${encodeURIComponent(task.id)}` : ''}`);
  const [value, setValue] = useState<string | null>(null);
  const [saved, setSaved] = useState<string | null>(null);
  const [editing, setEditing] = useState(false);
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState<string | null>(null);
  const savedContent = saved ?? data?.content ?? '';
  const content = value ?? savedContent;

  async function save() {
    setBusy(true);
    setStatus(null);
    try {
      await api('file', 'PUT', { path, content, task: task?.id });
      setSaved(content);
      setValue(null);
      setEditing(false);
      setStatus('Arquivo salvo');
    } catch (error) {
      setStatus(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  }

  function discard() {
    setEditing(false);
    setValue(null);
    setStatus(null);
  }

  return <>
    <div className="file-toolbar">
      <FileCode2 size={15} /><span className="grow mono">{path}</span>
      {data && !data.redacted && (editing ? <>
        <Button disabled={busy} onClick={discard}>Descartar</Button>
        <Button icon={Save} tone="primary" disabled={busy} onClick={() => void save()}>Salvar arquivo</Button>
      </> : <Button icon={Code2} onClick={() => { setEditing(true); setStatus(null); }}>Editar</Button>)}
    </div>
    <ErrorBox message={error} />
    {status && <p className="file-status" role="status">{status}</p>}
    {!data ? !error && <Loading /> : editing ?
      <textarea className="code-editor" aria-label={`Editar ${path}`} spellCheck={false} disabled={busy} value={content} onChange={event => setValue(event.target.value)} /> :
      <pre className="code-view">{savedContent.split('\n').map((line, index) => <span className="code-line" key={index}><span className="line-number" aria-hidden="true">{index + 1}</span><span>{line || ' '}</span></span>)}</pre>}
    {data?.redacted && <div className="error-box">Valores sensíveis foram ocultados. A edição está bloqueada para preservar o arquivo.</div>}
  </>;
}

export function Terminal({ data }: { data: Snapshot }) {
  const [command, setCommand] = useState(''); const [task, setTask] = useState(''); const [busy, setBusy] = useState(false); const [error, setError] = useState<string | null>(null);
  const running = busy || data.terminal.active;
  async function execute(event: React.FormEvent) { event.preventDefault(); if (!command.trim()) return; setBusy(true); setError(null); try { await api('terminal', 'POST', { command, task: task || null }); setCommand(''); } catch (error) { setError(error instanceof Error ? error.message : String(error)); } finally { setBusy(false); } }
  return <section className="terminal-view"><div className="listing-toolbar"><span className="toolbar-label"><TerminalIcon size={16} />Terminal do projeto</span><span className="spacer" /><select aria-label="Workspace do terminal" value={task} disabled={running} onChange={event => setTask(event.target.value)}><option value="">Checkout principal</option>{data.tasks.filter(task => task.workspace && task.mode === 'worktree').map(task => <option value={task.id} key={task.id}>{task.title}</option>)}</select>{running && <Button icon={Square} tone="danger" onClick={() => void api('terminal/cancel', 'POST').catch(error => setError(error.message))}>Interromper</Button>}</div><div className="terminal-history"><div className="terminal-welcome"><span className="terminal-logo">W</span><div><strong>WaveOS Terminal</strong><p>Comandos shell executados no workspace escolhido, com timeout e saída persistida.</p></div></div>{data.terminal.history.map(entry => <article className="terminal-entry" key={entry.id}><div><span className="blue">❯</span><strong>{entry.command}</strong><span className="spacer" /><small>{entry.state === 'running' ? 'Executando…' : entry.state === 'stopped' ? 'Interrompido' : `exit ${entry.exit_code}`}</small></div><pre>{entry.output || (entry.state === 'running' ? 'Aguardando saída…' : 'Sem saída.')}</pre><small className="muted">{entry.cwd}</small></article>)}</div><ErrorBox message={error} /><form className="terminal-composer" onSubmit={execute}><label className="shell-prompt" htmlFor="terminal-command">❯</label><input id="terminal-command" value={command} onChange={event => setCommand(event.target.value)} placeholder="Digite um comando shell…" disabled={running} autoComplete="off" spellCheck={false} /><Button type="submit" tone="primary" disabled={running || !command.trim()} icon={ArrowUpRight}>Executar</Button></form></section>;
}
