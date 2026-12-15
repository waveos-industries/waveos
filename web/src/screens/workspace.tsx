import { useEffect, useMemo, useRef, useState } from 'react';
import {
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  Code2,
  FileCode2,
  Folder,
  FolderGit2,
  FolderOpen,
  GitBranch,
  GitCommitHorizontal,
  GitCompareArrows,
  Save,
  Search,
  Terminal as TerminalIcon,
  Trash2,
  X,
} from 'lucide-react';
import { api, useResource } from '../api/api';
import {
  AsyncForm,
  Button,
  ConfirmDialog,
  Dialog,
  Empty,
  ErrorBox,
  Field,
  LineItem,
  Loading,
  PageHead,
  SectionHead,
  StateBadge,
  toast,
} from '../components/components';
import { highlightLine } from '../utils/highlight';
import { Shell } from '../components/shell';
import { activeStates } from '../utils/model';
import type { Snapshot, Task } from '../types';

interface TreeNode {
  name: string;
  path: string;
  kind: 'dir' | 'file';
  children: TreeNode[];
}

function buildFileTree(paths: string[]): TreeNode[] {
  const root: TreeNode[] = [];

  for (const fullPath of paths) {
    const parts = fullPath.split('/').filter(Boolean);
    let level = root;
    let acc = '';

    for (let i = 0; i < parts.length; i++) {
      const part = parts[i];
      acc = acc ? `${acc}/${part}` : part;
      const isFile = i === parts.length - 1;
      let existing = level.find(
        node => node.name === part && node.kind === (isFile ? 'file' : 'dir')
      );
      if (!existing) {
        existing = { name: part, path: acc, kind: isFile ? 'file' : 'dir', children: [] };
        level.push(existing);
      }
      level = existing.children;
    }
  }

  function sortNodes(nodes: TreeNode[]): TreeNode[] {
    nodes.sort((a, b) => {
      if (a.kind !== b.kind) return a.kind === 'dir' ? -1 : 1;
      return a.name.localeCompare(b.name);
    });
    for (const node of nodes) {
      if (node.children.length) sortNodes(node.children);
    }
    return nodes;
  }

  return sortNodes(root);
}

function FileTreeBranch({
  nodes,
  depth,
  selected,
  mode,
  expanded,
  forceExpand,
  onToggleDir,
  onSelectFile,
}: {
  nodes: TreeNode[];
  depth: number;
  selected: string | null;
  mode: 'files' | 'diff';
  expanded: Record<string, boolean>;
  forceExpand: boolean;
  onToggleDir: (path: string) => void;
  onSelectFile: (path: string) => void;
}) {
  return (
    <>
      {nodes.map(node => {
        if (node.kind === 'dir') {
          const isOpen = forceExpand || expanded[node.path] === true;
          return (
            <div key={node.path}>
              <button
                type="button"
                className="tree-dir"
                style={{ paddingLeft: `${8 + depth * 14}px` }}
                aria-expanded={isOpen}
                onClick={() => onToggleDir(node.path)}
              >
                {isOpen ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
                {isOpen ? <FolderOpen size={14} /> : <Folder size={14} />}
                <span>{node.name}</span>
              </button>
              {isOpen && (
                <FileTreeBranch
                  nodes={node.children}
                  depth={depth + 1}
                  selected={selected}
                  mode={mode}
                  expanded={expanded}
                  forceExpand={forceExpand}
                  onToggleDir={onToggleDir}
                  onSelectFile={onSelectFile}
                />
              )}
            </div>
          );
        }
        return (
          <button
            type="button"
            key={node.path}
            className={selected === node.path && mode === 'files' ? 'selected' : ''}
            style={{ paddingLeft: `${24 + depth * 14}px` }}
            onClick={() => onSelectFile(node.path)}
          >
            <FileCode2 size={14} />
            <span>{node.name}</span>
          </button>
        );
      })}
    </>
  );
}

export interface FileOpenOptions {
  mode?: 'files' | 'diff';
  file?: string | null;
}

export interface FileOpenRequest extends FileOpenOptions {
  id: number;
}

export function Worktrees({
  data,
  openFiles,
  open,
  openTerminal,
}: {
  data: Snapshot;
  openFiles: (task?: Task, options?: FileOpenOptions) => void;
  open: (task: Task) => void;
  openTerminal: () => void;
}) {
  const [committing, setCommitting] = useState<Task | null>(null);
  const [removing, setRemoving] = useState<Task | null>(null);
  const worktrees = data.tasks.filter(task => task.workspace && task.mode === 'worktree');

  return (
    <div className="page-content">
      <PageHead title="Workspaces" eyebrow="Checkout principal e worktrees preservadas" />
      <SectionHead title="Checkout principal" />
      <LineItem
        icon={FolderGit2}
        title={data.project.name}
        detail={<span className="mono">{data.project.path}</span>}
      >
        <Button icon={TerminalIcon} onClick={openTerminal}>
          Abrir terminal
        </Button>
        <Button icon={Code2} onClick={() => openFiles()}>
          Explorar arquivos
        </Button>
      </LineItem>
      <SectionHead title="Worktrees das tarefas" count={worktrees.length} />
      {worktrees.length ? (
        worktrees.map(task => {
          const busy = activeStates.includes(task.state);
          return (
            <LineItem
              key={task.id}
              icon={GitBranch}
              title={
                <button className="text-link" onClick={() => open(task)}>
                  {task.title}
                </button>
              }
              detail={
                <>
                  <span className="mono break">{task.workspace}</span>,{' '}
                  {busy ? 'em uso' : 'preservada para revisão'}
                </>
              }
            >
              <StateBadge task={task} />
              <Button icon={GitCompareArrows} onClick={() => openFiles(task, { mode: 'diff' })}>
                Ver diff
              </Button>
              <Button
                icon={GitCommitHorizontal}
                title="Fazer commit na branch da worktree"
                disabled={busy}
                onClick={() => setCommitting(task)}
              />
              <Button
                tone="danger quiet"
                icon={Trash2}
                title="Remover worktree"
                disabled={busy}
                onClick={() => setRemoving(task)}
              />
            </LineItem>
          );
        })
      ) : (
        <Empty icon={GitBranch} title="Cada tarefa pode ter seu próprio espaço">
          Ao executar uma tarefa em modo worktree, o checkout isolado aparecerá aqui.
        </Empty>
      )}
      <p className="page-note">
        As worktrees isolam arquivos e são preservadas ao terminar. Commits, merges e remoções
        continuam sob seu controle.
      </p>

      {committing && (
        <Dialog title={`Commit · ${committing.title}`} onClose={() => setCommitting(null)}>
          <AsyncForm
            label="Fazer commit"
            icon={GitCommitHorizontal}
            submit={async form => {
              const res = await api<{ commit: string }>(
                `worktrees/${encodeURIComponent(committing.id)}/commit`,
                'POST',
                {
                  message: String(form.get('message') ?? ''),
                }
              );
              setCommitting(null);
              toast(`Commit ${res.commit} criado na branch waveos/${committing.id}`, 'success');
            }}
          >
            <Field
              label="Mensagem do commit"
              hint={`Será gravado na branch waveos/${committing.id}.`}
            >
              <input name="message" required autoFocus defaultValue={`feat: ${committing.title}`} />
            </Field>
          </AsyncForm>
        </Dialog>
      )}

      {removing && (
        <ConfirmDialog
          title="Remover worktree"
          message={`Remover a worktree da tarefa "${removing.title}"? Alterações não commitadas nessa pasta serão descartadas.`}
          confirmLabel="Remover worktree"
          tone="danger"
          onConfirm={async () => {
            try {
              await api(`worktrees/${encodeURIComponent(removing.id)}`, 'DELETE');
              toast('Worktree removida', 'success');
            } catch (err) {
              toast(err instanceof Error ? err.message : String(err), 'error');
            }
          }}
          onClose={() => setRemoving(null)}
        />
      )}
    </div>
  );
}

export function Files({
  data,
  task,
  request,
}: {
  data: Snapshot;
  task?: Task;
  request?: FileOpenRequest;
}) {
  const [openFiles, setOpenFiles] = useState<string[]>(() => (request?.file ? [request.file] : []));
  const [selected, setSelected] = useState<string | null>(() => request?.file ?? null);
  const [search, setSearch] = useState('');
  const [mode, setMode] = useState<'files' | 'diff'>(() => request?.mode ?? 'files');
  const [appliedRequestId, setAppliedRequestId] = useState<number | undefined>(() => request?.id);
  const [expanded, setExpanded] = useState<Record<string, boolean>>({});
  const [docked, setDocked] = useState(false);
  const screenRef = useRef<HTMLDivElement>(null);

  if (request && request.id !== appliedRequestId) {
    setAppliedRequestId(request.id);
    if (request.mode) setMode(request.mode);
    if (request.file) {
      if (!openFiles.includes(request.file)) setOpenFiles([...openFiles, request.file]);
      setSelected(request.file);
    }
  }

  useEffect(() => {
    function toggle(event: KeyboardEvent) {
      if (!event.ctrlKey || event.code !== 'Backquote' || !screenRef.current?.offsetParent) return;
      const pane = screenRef.current.closest('.app-window');
      if (pane && !pane.classList.contains('focused')) return;
      event.preventDefault();
      setDocked(value => !value);
    }
    window.addEventListener('keydown', toggle);
    return () => window.removeEventListener('keydown', toggle);
  }, []);

  const suffix = task ? `?task=${encodeURIComponent(task.id)}` : '';
  const { data: listing, error } = useResource<{ root: string; files: string[] }>(
    `files${suffix}`,
    5000
  );

  const visibleFiles = useMemo(() => {
    const term = search.trim().toLowerCase();
    return (listing?.files ?? []).filter(path => !term || path.toLowerCase().includes(term));
  }, [listing, search]);

  const tree = useMemo(() => buildFileTree(visibleFiles), [visibleFiles]);

  function openFile(path: string) {
    setOpenFiles(previous => (previous.includes(path) ? previous : [...previous, path]));
    setSelected(path);
    setMode('files');
  }

  function closeFile(path: string) {
    const next = openFiles.filter(item => item !== path);
    if (selected === path)
      setSelected(next[Math.min(openFiles.indexOf(path), next.length - 1)] ?? null);
    setOpenFiles(next);
  }

  return (
    <div className="files-screen" ref={screenRef}>
      <PageHead title="Arquivos" eyebrow={task ? task.title : data.project.name}>
        <Button icon={TerminalIcon} onClick={() => setDocked(value => !value)}>
          {docked ? 'Ocultar terminal' : 'Abrir terminal'}
          <kbd>⌃`</kbd>
        </Button>
      </PageHead>
      <div className="files-view">
        <aside className="file-tree">
          <label className="search-box">
            <Search size={14} />
            <input
              aria-label="Filtrar arquivos"
              placeholder="Filtrar arquivos…"
              value={search}
              onChange={event => setSearch(event.target.value)}
            />
          </label>
          <div className="tree-scroll">
            <ErrorBox message={error} />
            {!listing && !error && <Loading />}
            {listing && visibleFiles.length > 0 && (
              <FileTreeBranch
                nodes={tree}
                depth={0}
                selected={selected}
                mode={mode}
                expanded={expanded}
                forceExpand={search.trim().length > 0}
                onToggleDir={path =>
                  setExpanded(previous => ({ ...previous, [path]: !previous[path] }))
                }
                onSelectFile={openFile}
              />
            )}
            {listing && !listing.files.length && (
              <p className="empty-table">Nenhum arquivo listado pelo Git.</p>
            )}
            {listing && listing.files.length > 0 && !visibleFiles.length && (
              <p className="empty-table">Nenhum arquivo corresponde ao filtro.</p>
            )}
          </div>
          <button
            className={`tree-diff ${mode === 'diff' ? 'selected' : ''}`}
            onClick={() => setMode('diff')}
          >
            <GitCompareArrows size={15} />
            Alterações do workspace
          </button>
        </aside>

        <div className="file-body">
          {openFiles.length > 0 && mode === 'files' && (
            <div className="file-tabs" role="tablist" aria-label="Arquivos abertos">
              {openFiles.map(filePath => {
                const name = filePath.split('/').pop() ?? filePath;
                const isActive = selected === filePath;
                return (
                  <div key={filePath} className={`file-tab ${isActive ? 'active' : ''}`}>
                    <button
                      type="button"
                      role="tab"
                      aria-selected={isActive}
                      title={filePath}
                      onClick={() => setSelected(filePath)}
                    >
                      <FileCode2 size={13} />
                      <span>{name}</span>
                    </button>
                    <button
                      type="button"
                      className="file-tab-close"
                      aria-label={`Fechar ${name}`}
                      onClick={() => closeFile(filePath)}
                    >
                      <X size={12} />
                    </button>
                  </div>
                );
              })}
            </div>
          )}
          {mode === 'diff' ? (
            <Diff task={task} />
          ) : selected ? (
            <Editor
              key={`${task?.id ?? 'root'}:${selected}`}
              path={selected}
              task={task}
              onClose={() => closeFile(selected)}
            />
          ) : (
            <Empty icon={FileCode2} title="Seu código, no contexto certo">
              Selecione um arquivo para ler ou editar, ou revise as alterações do workspace.
            </Empty>
          )}
          {docked && (
            <Shell
              project={data.project.path}
              task={task?.workspace && task.mode === 'worktree' ? task.id : ''}
              cwd={task?.workspace ?? data.project.path}
              docked
            />
          )}
        </div>
      </div>
    </div>
  );
}

interface ParsedDiffLine {
  kind: 'file' | 'meta' | 'hunk' | 'added' | 'removed' | 'context';
  oldLine: number | null;
  newLine: number | null;
  text: string;
}

function parseUnifiedDiff(diff: string): ParsedDiffLine[] {
  const result: ParsedDiffLine[] = [];
  let oldNum = 0;
  let newNum = 0;

  for (const line of diff.split('\n')) {
    if (line.startsWith('diff --git ')) {
      result.push({
        kind: 'file',
        oldLine: null,
        newLine: null,
        text: line.replace(/^diff --git /, ''),
      });
      continue;
    }
    if (
      line.startsWith('index ') ||
      line.startsWith('--- ') ||
      line.startsWith('+++ ') ||
      line.startsWith('new file') ||
      line.startsWith('deleted file')
    ) {
      result.push({ kind: 'meta', oldLine: null, newLine: null, text: line });
      continue;
    }
    const hunk = line.match(/^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/);
    if (hunk) {
      oldNum = Number(hunk[1]);
      newNum = Number(hunk[2]);
      result.push({ kind: 'hunk', oldLine: null, newLine: null, text: line });
      continue;
    }
    if (line.startsWith('+')) {
      result.push({ kind: 'added', oldLine: null, newLine: newNum++, text: line });
      continue;
    }
    if (line.startsWith('-')) {
      result.push({ kind: 'removed', oldLine: oldNum++, newLine: null, text: line });
      continue;
    }
    result.push({
      kind: 'context',
      oldLine: oldNum ? oldNum++ : null,
      newLine: newNum ? newNum++ : null,
      text: line,
    });
  }

  return result;
}

export function WorkspaceFilesPanel({
  task,
  selected,
  onSelect,
  enabled = true,
}: {
  task?: Task;
  selected: string | null;
  onSelect: (path: string | null) => void;
  enabled?: boolean;
}) {
  const [search, setSearch] = useState('');
  const [expanded, setExpanded] = useState<Record<string, boolean>>({});
  const suffix = task ? `?task=${encodeURIComponent(task.id)}` : '';
  const { data: listing, error } = useResource<{ root: string; files: string[] }>(
    `files${suffix}`,
    5000,
    enabled
  );

  const visibleFiles = useMemo(() => {
    const term = search.trim().toLowerCase();
    return (listing?.files ?? []).filter(path => !term || path.toLowerCase().includes(term));
  }, [listing, search]);

  const tree = useMemo(() => buildFileTree(visibleFiles), [visibleFiles]);

  if (selected) {
    return (
      <div className="inspector-file-viewer">
        <button type="button" className="inspector-file-back" onClick={() => onSelect(null)}>
          <ChevronLeft size={14} />
          Voltar para arquivos
        </button>
        <Editor
          key={`${task?.id ?? 'root'}:${selected}`}
          path={selected}
          task={task}
          onClose={() => onSelect(null)}
        />
      </div>
    );
  }

  return (
    <div className="inspector-files-panel">
      <label className="search-box">
        <Search size={14} />
        <input
          aria-label="Filtrar arquivos"
          placeholder="Filtrar arquivos…"
          value={search}
          onChange={event => setSearch(event.target.value)}
        />
      </label>
      <div className="tree-scroll">
        <ErrorBox message={error} />
        {!listing && !error && <Loading />}
        {listing && visibleFiles.length > 0 && (
          <FileTreeBranch
            nodes={tree}
            depth={0}
            selected={selected}
            mode="files"
            expanded={expanded}
            forceExpand={search.trim().length > 0}
            onToggleDir={path =>
              setExpanded(previous => ({ ...previous, [path]: !previous[path] }))
            }
            onSelectFile={onSelect}
          />
        )}
        {listing && !listing.files.length && (
          <p className="empty-table">Nenhum arquivo listado pelo Git.</p>
        )}
        {listing && listing.files.length > 0 && !visibleFiles.length && (
          <p className="empty-table">Nenhum arquivo corresponde ao filtro.</p>
        )}
      </div>
    </div>
  );
}

export function Diff({ task, enabled = true }: { task?: Task; enabled?: boolean }) {
  const { data, error } = useResource<{ diff: string; truncated: boolean; exit_code: number }>(
    `diff${task ? `?task=${encodeURIComponent(task.id)}` : ''}`,
    2500,
    enabled
  );
  const diffText = data?.diff;
  const parsed = useMemo(() => (diffText ? parseUnifiedDiff(diffText) : []), [diffText]);

  return (
    <>
      <div className="file-toolbar">
        <GitCompareArrows size={15} />
        <span>Alterações em relação a HEAD</span>
      </div>
      <ErrorBox message={error} />
      {!data ? (
        !error && <Loading />
      ) : data.exit_code !== 0 ? (
        <pre className="code-view">{data.diff}</pre>
      ) : data.diff ? (
        <div className="diff-table" role="region" aria-label="Diff do workspace">
          {parsed.map((row, index) => (
            <div key={index} className={`diff-row diff-${row.kind}`}>
              <span className="diff-gutter">{row.oldLine ?? ''}</span>
              <span className="diff-gutter">{row.newLine ?? ''}</span>
              <span className="diff-text">{row.text || ' '}</span>
            </div>
          ))}
        </div>
      ) : (
        <Empty icon={GitCompareArrows} title="Nenhuma alteração rastreada">
          Arquivos novos ainda não rastreados podem ser inspecionados no explorador.
        </Empty>
      )}
      {data?.truncated && <p className="error-box">O diff excede o limite de exibição.</p>}
    </>
  );
}

function Editor({ path, task, onClose }: { path: string; task?: Task; onClose: () => void }) {
  const { data, error } = useResource<{ path: string; content: string; redacted: boolean }>(
    `file?path=${encodeURIComponent(path)}${task ? `&task=${encodeURIComponent(task.id)}` : ''}`
  );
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
      toast(`Salvo: ${path}`, 'success');
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      setStatus(message);
      toast(message, 'error');
    } finally {
      setBusy(false);
    }
  }

  function discard() {
    setEditing(false);
    setValue(null);
    setStatus(null);
  }

  return (
    <>
      <div className="file-toolbar">
        <FileCode2 size={15} />
        <span className="grow mono">{path}</span>
        {data &&
          !data.redacted &&
          (editing ? (
            <>
              <Button disabled={busy} onClick={discard}>
                Descartar
              </Button>
              <Button icon={Save} tone="primary" disabled={busy} onClick={() => void save()}>
                Salvar arquivo
              </Button>
            </>
          ) : (
            <Button
              icon={Code2}
              onClick={() => {
                setEditing(true);
                setStatus(null);
              }}
            >
              Editar
            </Button>
          ))}
        <Button tone="quiet" icon={X} title="Fechar arquivo" onClick={onClose} />
      </div>
      <ErrorBox message={error} />
      {status && (
        <p className="file-status" role="status">
          {status}
        </p>
      )}
      {!data ? (
        !error && <Loading />
      ) : editing ? (
        <textarea
          className="code-editor"
          aria-label={`Editar ${path}`}
          spellCheck={false}
          disabled={busy}
          value={content}
          onChange={event => setValue(event.target.value)}
        />
      ) : (
        <pre className="code-view">
          {savedContent.split('\n').map((line, index) => (
            <span className="code-line" key={index}>
              <span className="line-number" aria-hidden="true">
                {index + 1}
              </span>
              <span>{highlightLine(line, path)}</span>
            </span>
          ))}
        </pre>
      )}
      {data?.redacted && (
        <div className="error-box">
          Valores sensíveis foram ocultados. A edição está bloqueada para preservar o arquivo.
        </div>
      )}
    </>
  );
}

export function Terminal({ data }: { data: Snapshot }) {
  const [task, setTask] = useState('');

  return (
    <section className="terminal-view">
      <PageHead title="Terminal" eyebrow="Shell interativo no workspace">
        <select
          aria-label="Workspace do terminal"
          value={task}
          onChange={event => setTask(event.target.value)}
        >
          <option value="">Checkout principal</option>
          {data.tasks
            .filter(item => item.workspace && item.mode === 'worktree')
            .map(item => (
              <option value={item.id} key={item.id}>
                {item.title}
              </option>
            ))}
        </select>
      </PageHead>
      <Shell
        project={data.project.path}
        task={task}
        cwd={data.tasks.find(item => item.id === task)?.workspace ?? data.project.path}
      />
    </section>
  );
}
