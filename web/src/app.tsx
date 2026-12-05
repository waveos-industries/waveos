import { useEffect, useState } from 'react';
import { Activity, Bell, Bot, Cable, CircleDollarSign, FolderGit2, GitBranch, Home, ListTodo, MessageSquare, Moon, PanelLeftClose, PanelLeftOpen, Plus, Repeat, Search, Settings2, Sparkles, SplitSquareHorizontal, Store, Sun, Terminal as TerminalIcon, Timer, Waves, X, type LucideIcon } from 'lucide-react';
import { api, useSnapshot } from './api';
import { Dialog, Empty, ErrorBox, IconButton, Loading } from './components';
import { Dashboard } from './dashboard';
import { Sessions, SessionDetail } from './sessions';
import { TaskForm } from './task-form';
import { Agents } from './agents';
import { Marketplace } from './marketplace';
import { Automations } from './automations';
import { Loops } from './loops';
import { Connections } from './connections';
import { Operations } from './overview';
import { Budget, Settings, PlanDialog } from './settings';
import { Files, Terminal, Worktrees } from './workspace';
import { filtered } from './model';
import type { Snapshot, Tab, Task, View } from './types';

const views: { id: View; title: string; icon: LucideIcon; shortcut?: string }[] = [
  { id: 'home', title: 'Visão geral', icon: Home },
  { id: 'sessions', title: 'Sessões', icon: MessageSquare },
  { id: 'tasks', title: 'Tarefas', icon: ListTodo },
  { id: 'agents', title: 'Agentes', icon: Bot },
  { id: 'marketplace', title: 'Marketplace', icon: Store },
  { id: 'loops', title: 'Loops', icon: Repeat },
  { id: 'connections', title: 'Conexões', icon: Cable },
  { id: 'operations', title: 'Operação', icon: Activity },
  { id: 'automations', title: 'Automações', icon: Timer },
  { id: 'worktrees', title: 'Workspaces', icon: GitBranch },
  { id: 'files', title: 'Arquivos', icon: FolderGit2 },
  { id: 'terminal', title: 'Terminal', icon: TerminalIcon },
  { id: 'budget', title: 'Uso e orçamento', icon: CircleDollarSign },
  { id: 'settings', title: 'Configurações', icon: Settings2 },
];
const firstTab: Tab = { key: 'home', view: 'home', title: 'Visão geral' };
function loadLayout(): { tabs: Tab[]; active: string; split: boolean } {
  try { const parsed: unknown = JSON.parse(localStorage.getItem('waveos.layout') || 'null'); if (parsed && typeof parsed === 'object' && 'tabs' in parsed && Array.isArray(parsed.tabs)) { const tabs = parsed.tabs.filter((tab): tab is Tab => Boolean(tab && typeof tab === 'object' && typeof tab.key === 'string' && typeof tab.title === 'string' && views.some(view => view.id === tab.view))); if (tabs.length) return { tabs, active: 'active' in parsed && typeof parsed.active === 'string' && tabs.some(tab => tab.key === parsed.active) ? parsed.active : tabs[0].key, split: false }; } } catch { return { tabs: [firstTab], active: 'home', split: false }; }
  return { tabs: [firstTab], active: 'home', split: false };
}

export function App() {
  const { data, connected, error, upsert } = useSnapshot();
  const [layout, setLayout] = useState(loadLayout); const [palette, setPalette] = useState(false); const [search, setSearch] = useState(''); const [creating, setCreating] = useState(false); const [seed,setSeed]=useState<Task|null>(null); const [editing, setEditing] = useState<Task | null>(null); const [planning, setPlanning] = useState(false); const [railExpanded, setRailExpanded] = useState(false); const [theme, setTheme] = useState(() => localStorage.getItem('waveos.theme') === 'light' ? 'light' : 'dark');
  useEffect(() => { document.documentElement.dataset.theme = theme; localStorage.setItem('waveos.theme', theme); }, [theme]);
  useEffect(() => { localStorage.setItem('waveos.layout', JSON.stringify(layout)); }, [layout]);
  useEffect(() => {
    function key(event: KeyboardEvent) { if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k') { event.preventDefault(); setPalette(open => !open); } if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'n' && event.shiftKey) { event.preventDefault(); setCreating(true); } }
    window.addEventListener('keydown', key); return () => window.removeEventListener('keydown', key);
  }, []);
  function addTab(tab: Tab) { setLayout(previous => ({ ...previous, active: tab.key, tabs: previous.tabs.some(item => item.key === tab.key) ? previous.tabs : [...previous.tabs, tab] })); }
  function navigate(view: View) { addTab({ key: view, view, title: views.find(item => item.id === view)?.title ?? view }); setPalette(false); }
  function open(task: Task) { upsert(task); addTab({ key: `task:${task.id}`, view: 'sessions', task: task.id, title: task.title }); setPalette(false); }
  function files(task?: Task) { addTab({ key: task ? `files:${task.id}` : 'files', view: 'files', title: task ? `Arquivos · ${task.title}` : 'Arquivos', task: task?.id }); }
  function closeTab(key: string) { setLayout(previous => { const tabs = previous.tabs.filter(tab => tab.key !== key); return { ...previous, tabs: tabs.length ? tabs : [firstTab], active: previous.active === key ? tabs.at(-1)?.key ?? 'home' : previous.active, split: previous.split && tabs.length > 1 }; }); }
  function toggleSplit() { setLayout(previous => previous.tabs.length < 2 ? { tabs: [...previous.tabs, { key: 'sessions', view: 'sessions', title: 'Sessões' }], active: previous.active, split: true } : { ...previous, split: !previous.split }); }
  const active = layout.tabs.find(tab => tab.key === layout.active) ?? layout.tabs[0];
  const secondary = layout.split ? layout.tabs.find(tab => tab.key !== active.key) : undefined;
  const needs = data?.tasks.filter(task => task.state === 'NeedsYou').length ?? 0;
  function surface(tab: Tab) {
    if (!data) return <div className="startup"><span className="startup-mark"><Waves size={36} /></span><h1>WaveOS</h1><Loading /><ErrorBox message={error} /></div>;
    const task = tab.task ? data.tasks.find(task => task.id === tab.task) : undefined;
    if (tab.task && tab.view === 'sessions') return task ? <SessionDetail id={task.id} key={task.id} data={data} edit={setEditing} openFiles={files} followup={task => { setEditing(null);setSeed(task); setCreating(true); }} /> : <Empty icon={MessageSquare} title="Esta tarefa não está neste projeto">Abra uma tarefa pelo quadro de sessões.</Empty>;
    switch (tab.view) {
      case 'home': return <Dashboard data={data} open={open} navigate={navigate} create={() => setCreating(true)} />;
      case 'sessions': return <Sessions data={data} open={open} create={() => setCreating(true)} />;
      case 'tasks': return <Sessions data={data} open={open} create={() => setCreating(true)} list />;
      case 'agents': return <Agents data={data} />;
      case 'marketplace': return <Marketplace data={data} />;
      case 'connections': return <Connections data={data} />;
      case 'loops': return <Loops data={data} />;
      case 'operations': return <Operations profile={data.active_profile} />;
      case 'automations': return <Automations data={data} />;
      case 'worktrees': return <Worktrees data={data} openFiles={files} open={open} />;
      case 'files': return <Files key={tab.key} data={data} task={task} />;
      case 'terminal': return <Terminal data={data} />;
      case 'budget': return <Budget data={data} open={open} />;
      case 'settings': return <Settings data={data} />;
    }
  }
  return <div className={`shell ${railExpanded ? 'rail-expanded' : ''}`}><a href="#workspace" className="skip-link">Ir para o conteúdo</a><header className="menubar"><button className="brand" onClick={() => navigate('home')} aria-label="WaveOS · início"><span className="brand-mark"><Waves size={19} strokeWidth={2} /></span><strong>Wave<span>OS</span></strong></button><span className="menubar-divider" /><span className="project-chip"><FolderGit2 size={14} /><span>{data?.project.name ?? 'Projeto local'}</span><span className="local-label">Local</span></span>{data && data.profiles.length > 0 && <select className="project-chip" aria-label="Perfil ativo" value={data.active_profile} onChange={event => { void api(`profiles/${encodeURIComponent(event.target.value)}/activate`, 'POST'); }}>{data.profiles.map(profile => <option key={profile.id} value={profile.id}>{profile.name}</option>)}</select>}<nav className="app-menus" aria-label="Menus do aplicativo"><button onClick={() => setCreating(true)}>Nova tarefa</button><button onClick={() => setPlanning(true)}>Planejar</button><button onClick={() => navigate('settings')}>Configurações</button></nav><span className="spacer" /><span className={`live-state ${connected ? 'online' : ''}`}><i />{connected ? 'Conectado' : data ? 'Reconectando…' : 'Conectando…'}</span><IconButton icon={theme === 'dark' ? Sun : Moon} label={theme === 'dark' ? 'Usar tema claro' : 'Usar tema escuro'} onClick={() => setTheme(previous => previous === 'dark' ? 'light' : 'dark')} /><button className={`attention-button ${needs ? 'has-attention' : ''}`} aria-label={`${needs} decisões pendentes`} title="Decisões pendentes" onClick={() => navigate('sessions')}><Bell size={17} />{needs > 0 && <span>{needs}</span>}</button><button className="command-button" onClick={() => setPalette(true)} aria-label="Buscar comandos e tarefas"><Search size={15} /><kbd>⌘ K</kbd></button></header><aside className="dock"><div className="dock-primary"><button className="dock-new" onClick={() => setCreating(true)} title="Nova tarefa" aria-label="Nova tarefa"><Plus size={19} />{railExpanded && <span>Nova tarefa</span>}</button><div className="dock-divider" />{views.filter(view => view.id !== 'settings').map(view => <button className={`dock-item ${active.view === view.id ? 'active' : ''}`} key={view.id} aria-label={view.title} aria-current={active.view === view.id ? 'page' : undefined} title={view.title} onClick={() => navigate(view.id)}><view.icon size={19} strokeWidth={1.6} />{railExpanded && <span>{view.title}</span>}{view.id === 'sessions' && needs > 0 && <i className="dock-badge" />}</button>)}</div><div className="dock-bottom"><button className={`dock-item ${active.view === 'settings' ? 'active' : ''}`} aria-label="Configurações" title="Configurações" onClick={() => navigate('settings')}><Settings2 size={19} />{railExpanded && <span>Configurações</span>}</button><button className="dock-item" aria-label={railExpanded ? 'Recolher navegação' : 'Expandir navegação'} title={railExpanded ? 'Recolher navegação' : 'Expandir navegação'} onClick={() => setRailExpanded(previous => !previous)}>{railExpanded ? <PanelLeftClose size={18} /> : <PanelLeftOpen size={18} />}{railExpanded && <span>Recolher</span>}</button><span className="dock-version">{data?.version ?? '0.1.0'}</span></div></aside><main className="desktop" id="workspace"><div className="tab-strip"><div className="tabs" role="tablist" aria-label="Abas abertas" onKeyDown={event=>{if(!['ArrowLeft','ArrowRight','Home','End'].includes(event.key)||(event.target as HTMLElement).getAttribute('role')!=='tab')return;event.preventDefault();const tabs=Array.from(event.currentTarget.querySelectorAll<HTMLButtonElement>('[role="tab"]'));const current=tabs.indexOf(event.target as HTMLButtonElement);const index=event.key==='Home'?0:event.key==='End'?tabs.length-1:(current+(event.key==='ArrowRight'?1:-1)+tabs.length)%tabs.length;tabs[index]?.click();tabs[index]?.focus();}}>{layout.tabs.map(tab => { const Icon = tab.task && tab.view === 'sessions' ? MessageSquare : views.find(view => view.id === tab.view)?.icon ?? Home; return <div className={`desktop-tab ${active.key === tab.key ? 'active' : ''}`} key={tab.key}><button role="tab" id={`tab-${tab.key}`} tabIndex={active.key===tab.key?0:-1} aria-selected={active.key === tab.key} aria-controls={`panel-${tab.key}`} onClick={() => setLayout(previous => ({ ...previous, active: tab.key }))}><Icon size={14} /><span>{tab.title}</span></button><button className="close-tab" aria-label={`Fechar aba ${tab.title}`} onClick={() => closeTab(tab.key)}><X size={12} /></button></div>; })}<button className="new-tab" aria-label="Abrir aplicativo" title="Abrir aplicativo" onClick={() => setPalette(true)}><Plus size={15} /></button></div><button className={`split-control ${layout.split ? 'active' : ''}`} onClick={toggleSplit} aria-label={layout.split ? 'Fechar divisão' : 'Dividir painéis'} title="Dividir painéis"><SplitSquareHorizontal size={16} /></button></div>{error && data && <ErrorBox message={error} />}<div className={`window-stage ${secondary ? 'split' : ''}`} id="window-content">{layout.tabs.map(tab => <section className={`app-window ${tab.key===active.key ? 'focused' : ''}`} key={tab.key} role="tabpanel" id={`panel-${tab.key}`} aria-labelledby={`tab-${tab.key}`} hidden={tab.key!==active.key&&tab.key!==secondary?.key}><header className="window-head"><div className="window-title"><span className="window-dot" /><span>{tab.task&&tab.view==='sessions'?'Sessão':tab.title}</span>{data&&<small>{data.project.name}</small>}</div><span className="spacer" />{tab.view==='home'&&<button className="window-action" onClick={()=>setPlanning(true)}><Sparkles size={13}/>Planejar</button>}<button className="window-close" aria-label={`Fechar ${tab.title}`} onClick={()=>tab.key===secondary?.key?setLayout(previous=>({...previous,split:false})):closeTab(tab.key)}><X size={15}/></button></header><div className="window-content">{surface(tab)}</div></section>)}</div><footer className="system-status"><span><i className={connected ? 'online' : ''} />{connected ? 'Daemon local conectado' : 'Aguardando conexão'}</span><span className="spacer" /><span>{data?.tasks.filter(task => ['Slicing', 'Routing', 'InProgress', 'Verifying'].includes(task.state)).length ?? 0} em execução</span><span>WaveOS</span></footer></main>{palette && <Dialog title="Ir para…" onClose={() => setPalette(false)}><div className="palette-search"><Search size={18} /><input autoFocus aria-label="Buscar comandos e tarefas" placeholder="Busque aplicativos e tarefas…" value={search} onChange={event => setSearch(event.target.value)} /></div><div className="palette-results"><p className="eyebrow">Aplicativos</p>{views.filter(view => view.title.toLowerCase().includes(search.toLowerCase())).map(view => <button key={view.id} onClick={() => navigate(view.id)}><view.icon size={17} /><span>{view.title}</span><kbd>↵</kbd></button>)}<button onClick={() => { setCreating(true); setPalette(false); }}><Plus size={17} /><span>Nova tarefa</span><kbd>⇧ ⌘ N</kbd></button>{data && filtered(data.tasks, search).length > 0 && <><p className="eyebrow">Tarefas</p>{filtered(data.tasks, search).slice(0, 12).map(task => <button key={task.id} onClick={() => open(task)}><MessageSquare size={16} /><span>{task.title}</span><small>{task.id}</small></button>)}</>}</div></Dialog>}{data && (creating || editing) && <TaskForm key={editing?.id ?? 'new'} data={data} task={editing ?? undefined} seed={seed ?? undefined} onClose={() => { setCreating(false); setEditing(null);setSeed(null); }} onCreated={open} />}{data && planning && <PlanDialog close={() => setPlanning(false)} />}</div>;
}
