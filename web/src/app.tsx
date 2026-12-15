import { useEffect, useRef, useState } from 'react';
import {
  Bell,
  Bot,
  ChevronDown,
  CircleDollarSign,
  FolderGit2,
  FolderPlus,
  GitBranch,
  Home,
  ListTodo,
  Menu,
  MessageSquare,
  Moon,
  PanelLeftClose,
  PanelLeftOpen,
  Plus,
  Search,
  Settings2,
  Sparkles,
  SplitSquareHorizontal,
  Store,
  Sun,
  Terminal as TerminalIcon,
  Timer,
  Trash2,
  X,
  type LucideIcon,
} from 'lucide-react';
import { api, useResource, useSnapshot } from './api/api';
import {
  AsyncForm,
  Button,
  Dialog,
  Empty,
  ErrorBox,
  Field,
  Loading,
  ToastHost,
  toast,
  WaveMark,
} from './components/components';
import { PersonCrest, useMe } from './components/me';
import { Dashboard } from './screens/dashboard';
import { Sessions, SessionDetail } from './screens/sessions';
import { TaskForm } from './components/task-form';
import { Agents } from './screens/agents';
import { Marketplace } from './screens/marketplace';
import { Automations } from './screens/automations';
import { Budget, Settings, PlanDialog } from './screens/settings';
import {
  Files,
  Terminal,
  Worktrees,
  type FileOpenOptions,
  type FileOpenRequest,
} from './screens/workspace';
import {
  closeTabInLayout,
  firstTab,
  isSessionTab,
  navigateLayout,
  normalizeLayout,
  openTabInLayout,
  shouldShowTabStrip,
  type LayoutState,
} from './utils/layout';
import { filtered } from './utils/model';
import type { Tab, Task, View } from './types';

const views: { id: View; title: string; icon: LucideIcon; shortcut?: string }[] = [
  { id: 'home', title: 'Visão geral', icon: Home },
  { id: 'sessions', title: 'Sessões', icon: MessageSquare },
  { id: 'tasks', title: 'Tarefas', icon: ListTodo },
  { id: 'agents', title: 'Agentes', icon: Bot },
  { id: 'marketplace', title: 'Marketplace', icon: Store },
  { id: 'automations', title: 'Automações', icon: Timer },
  { id: 'worktrees', title: 'Workspaces', icon: GitBranch },
  { id: 'files', title: 'Arquivos', icon: FolderGit2 },
  { id: 'terminal', title: 'Terminal', icon: TerminalIcon },
  { id: 'budget', title: 'Uso e orçamento', icon: CircleDollarSign },
  { id: 'settings', title: 'Configurações', icon: Settings2 },
];

const navGroups: { label: string; views: View[] }[] = [
  { label: 'Trabalho', views: ['home', 'sessions', 'tasks', 'automations'] },
  { label: 'Agentes', views: ['agents', 'marketplace'] },
  { label: 'Projeto', views: ['worktrees', 'files', 'terminal', 'budget'] },
];

function loadLayout(): LayoutState {
  try {
    const parsed: unknown = JSON.parse(localStorage.getItem('waveos.layout') || 'null');
    if (parsed && typeof parsed === 'object' && 'tabs' in parsed && Array.isArray(parsed.tabs)) {
      const tabs = parsed.tabs.filter((tab): tab is Tab =>
        Boolean(
          tab &&
          typeof tab === 'object' &&
          typeof tab.key === 'string' &&
          typeof tab.title === 'string' &&
          views.some(view => view.id === tab.view)
        )
      );
      if (tabs.length) {
        const active =
          'active' in parsed && typeof parsed.active === 'string' ? parsed.active : undefined;
        return normalizeLayout(tabs, active);
      }
    }
  } catch {
    return { tabs: [firstTab], active: firstTab.key, split: false };
  }
  return { tabs: [firstTab], active: firstTab.key, split: false };
}

function loadSplitRatio(): number {
  const raw = Number(localStorage.getItem('waveos.splitRatio'));
  return Number.isFinite(raw) && raw >= 25 && raw <= 75 ? raw : 50;
}

interface PaletteAction {
  key: string;
  group: 'app' | 'task';
  label: string;
  meta?: string;
  shortcut?: string;
  icon: LucideIcon;
  run: () => void;
}

export function App() {
  const { data, connected, error, upsert } = useSnapshot();
  const [layout, setLayout] = useState(loadLayout);
  const [splitRatio, setSplitRatio] = useState(loadSplitRatio);
  const [draggingSplit, setDraggingSplit] = useState(false);
  const [palette, setPalette] = useState(false);
  const [search, setSearch] = useState('');
  const [paletteIndex, setPaletteIndex] = useState(0);
  const [creating, setCreating] = useState(false);
  const [seed, setSeed] = useState<Task | null>(null);
  const [editing, setEditing] = useState<Task | null>(null);
  const [planning, setPlanning] = useState(false);
  const [projectsOpen, setProjectsOpen] = useState(false);
  const [railPreference, setRailPreference] = useState(
    () => localStorage.getItem('waveos.sidebar') !== 'collapsed'
  );
  const [sessionRailOverride, setSessionRailOverride] = useState<{
    key: string;
    expanded: boolean;
  } | null>(null);
  const [menuOpen, setMenuOpen] = useState(false);
  const [peek, setPeek] = useState<false | 'open' | 'closing'>(false);
  const peekTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const [theme, setTheme] = useState(() =>
    localStorage.getItem('waveos.theme') === 'light' ? 'light' : 'dark'
  );
  const { me } = useMe();
  const accent = me.accent;
  const [settingsVisit, setSettingsVisit] = useState(0);
  const [fileRequests, setFileRequests] = useState<Record<string, FileOpenRequest>>({});
  const fileRequestSeq = useRef(0);
  const stageRef = useRef<HTMLDivElement>(null);
  const tabsRef = useRef<HTMLDivElement>(null);
  const [tabFade, setTabFade] = useState({ left: false, right: false });

  const active = layout.tabs.find(tab => tab.key === layout.active) ?? layout.tabs[0];
  const secondary = layout.split ? layout.tabs.find(tab => tab.key !== active.key) : undefined;
  const inSessionDetail = isSessionTab(active) || isSessionTab(secondary);
  const railExpanded = inSessionDetail
    ? sessionRailOverride?.key === active.key
      ? sessionRailOverride.expanded
      : false
    : railPreference;
  const showTabStrip = shouldShowTabStrip(layout);
  const showDockTip = !railExpanded && !peek && !menuOpen;

  function syncTabFade() {
    const element = tabsRef.current;
    if (!element) return;
    const left = element.scrollLeft > 1;
    const right = element.scrollLeft + element.clientWidth < element.scrollWidth - 1;
    setTabFade(previous =>
      previous.left === left && previous.right === right ? previous : { left, right }
    );
  }

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    localStorage.setItem('waveos.theme', theme);
  }, [theme]);

  useEffect(() => {
    document.documentElement.dataset.accent = accent;
    localStorage.setItem('waveos.accent', accent);
  }, [accent]);

  useEffect(() => {
    localStorage.setItem('waveos.sidebar', railPreference ? 'expanded' : 'collapsed');
  }, [railPreference]);

  useEffect(() => {
    localStorage.setItem('waveos.layout', JSON.stringify(layout));
  }, [layout]);

  useEffect(() => {
    if (!showTabStrip) return;
    document
      .getElementById(`tab-${layout.active}`)
      ?.parentElement?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    const element = tabsRef.current;
    if (!element) return;
    syncTabFade();
    const frame = requestAnimationFrame(syncTabFade);
    const observer = new ResizeObserver(syncTabFade);
    observer.observe(element);
    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
    };
  }, [layout.active, layout.tabs.length, showTabStrip, railExpanded, data]);

  useEffect(() => {
    localStorage.setItem('waveos.splitRatio', String(splitRatio));
  }, [splitRatio]);

  useEffect(() => {
    function key(event: KeyboardEvent) {
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k') {
        event.preventDefault();
        setSearch('');
        setPaletteIndex(0);
        setPalette(open => !open);
      }
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'n' && event.shiftKey) {
        event.preventDefault();
        setCreating(true);
      }
    }
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, []);

  useEffect(() => {
    if (!draggingSplit) return;
    function onMove(event: PointerEvent) {
      const stage = stageRef.current;
      if (!stage) return;
      const rect = stage.getBoundingClientRect();
      if (rect.width <= 0) return;
      const pct = ((event.clientX - rect.left) / rect.width) * 100;
      setSplitRatio(Math.min(75, Math.max(25, Math.round(pct * 10) / 10)));
    }
    function onUp() {
      setDraggingSplit(false);
    }
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
    window.addEventListener('pointercancel', onUp);
    return () => {
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
      window.removeEventListener('pointercancel', onUp);
    };
  }, [draggingSplit]);

  function openPeek() {
    clearTimeout(peekTimer.current);
    setPeek('open');
  }

  function closePeek() {
    if (peek !== 'open') return;
    setPeek('closing');
    peekTimer.current = setTimeout(() => setPeek(false), 220);
  }

  function resetTransientNavigation() {
    clearTimeout(peekTimer.current);
    setPeek(false);
    setMenuOpen(false);
    setSessionRailOverride(null);
  }

  function addTab(tab: Tab) {
    resetTransientNavigation();
    setLayout(previous => openTabInLayout(previous, tab));
  }

  function navigate(view: View) {
    const title = views.find(item => item.id === view)?.title ?? view;
    resetTransientNavigation();
    setLayout(previous => navigateLayout(previous, view, title));
    setPalette(false);
  }

  function open(task: Task) {
    upsert(task);
    addTab({ key: `task:${task.id}`, view: 'sessions', task: task.id, title: task.title });
    setPalette(false);
  }

  function switchSession(from: string, task: Task) {
    const key = `task:${task.id}`;
    const tab: Tab = { key, view: 'sessions', task: task.id, title: task.title };
    upsert(task);
    resetTransientNavigation();
    setLayout(previous => ({
      ...previous,
      active: key,
      tabs: previous.tabs.some(item => item.key === key)
        ? previous.tabs
        : previous.tabs.map(item => (item.key === `task:${from}` ? tab : item)),
    }));
  }

  function files(task?: Task, options?: FileOpenOptions) {
    const key = task ? `files:${task.id}` : 'files';
    if (options && (options.mode || options.file)) {
      fileRequestSeq.current += 1;
      const request: FileOpenRequest = {
        id: fileRequestSeq.current,
        mode: options.mode,
        file: options.file,
      };
      setFileRequests(previous => ({ ...previous, [key]: request }));
    }
    if (!task) {
      navigate('files');
      return;
    }
    addTab({
      key,
      view: 'files',
      title: `Arquivos · ${task.title}`,
      task: task.id,
    });
  }

  function closeTab(key: string) {
    setSessionRailOverride(null);
    setLayout(previous => closeTabInLayout(previous, key));
  }

  function toggleSplit() {
    setLayout(previous =>
      previous.tabs.length < 2
        ? {
            tabs: [...previous.tabs, { key: 'sessions', view: 'sessions', title: 'Sessões' }],
            active: previous.active,
            split: true,
          }
        : { ...previous, split: !previous.split }
    );
  }

  const needs = data?.tasks.filter(task => task.state === 'NeedsYou').length ?? 0;
  const running =
    data?.tasks.filter(task =>
      ['Slicing', 'Routing', 'InProgress', 'Verifying'].includes(task.state)
    ).length ?? 0;

  const paletteActions: PaletteAction[] = [
    ...views
      .filter(view => view.title.toLowerCase().includes(search.toLowerCase()))
      .map(view => ({
        key: `view:${view.id}`,
        group: 'app' as const,
        label: view.title,
        shortcut: '↵',
        icon: view.icon,
        run: () => navigate(view.id),
      })),
    ...['Nova tarefa']
      .filter(label => label.toLowerCase().includes(search.toLowerCase()))
      .map(label => ({
        key: 'action:new-task',
        group: 'app' as const,
        label,
        shortcut: '⇧ ⌘ N',
        icon: Plus,
        run: () => {
          setCreating(true);
          setPalette(false);
        },
      })),
    ...(data
      ? filtered(data.tasks, search)
          .slice(0, 12)
          .map(task => ({
            key: `task:${task.id}`,
            group: 'task' as const,
            label: task.title,
            meta: task.id,
            icon: MessageSquare,
            run: () => open(task),
          }))
      : []),
  ];

  const safePaletteIndex = paletteActions.length
    ? Math.min(paletteIndex, paletteActions.length - 1)
    : 0;

  function navButton(id: View) {
    const view = views.find(item => item.id === id);
    if (!view) return null;
    return (
      <button
        className={`dock-item ${active.view === view.id ? 'active' : ''}`}
        key={view.id}
        aria-label={view.title}
        aria-current={active.view === view.id ? 'page' : undefined}
        onClick={() => navigate(view.id)}
      >
        <view.icon size={17} strokeWidth={1.6} />
        <span className="dock-label">{view.title}</span>
        {showDockTip && (
          <span className="dock-tip" aria-hidden="true">
            {view.title}
          </span>
        )}
        {view.id === 'sessions' && needs > 0 && (
          <span className="dock-count">{needs > 9 ? '9+' : needs}</span>
        )}
      </button>
    );
  }

  function openPalette() {
    setSearch('');
    setPaletteIndex(0);
    setPalette(true);
    setMenuOpen(false);
  }

  function surface(tab: Tab, visible: boolean) {
    if (!data) {
      return (
        <div className="startup">
          <span className="startup-mark">
            <WaveMark size={36} />
          </span>
          <h1>WaveOS</h1>
          <Loading />
          <ErrorBox message={error} />
        </div>
      );
    }
    const task = tab.task ? data.tasks.find(item => item.id === tab.task) : undefined;
    if (tab.task && tab.view === 'sessions') {
      return task ? (
        <SessionDetail
          id={task.id}
          key={task.id}
          data={data}
          visible={visible}
          edit={setEditing}
          open={next => switchSession(task.id, next)}
          openFiles={files}
          create={() => setCreating(true)}
          followup={next => {
            setEditing(null);
            setSeed(next);
            setCreating(true);
          }}
        />
      ) : (
        <Empty icon={MessageSquare} title="Esta tarefa não está neste projeto">
          Abra uma tarefa pelo quadro de sessões.
        </Empty>
      );
    }
    switch (tab.view) {
      case 'home':
        return (
          <Dashboard data={data} open={open} navigate={navigate} create={() => setCreating(true)} />
        );
      case 'sessions':
        return <Sessions data={data} open={open} create={() => setCreating(true)} />;
      case 'tasks':
        return <Sessions data={data} open={open} create={() => setCreating(true)} list />;
      case 'agents':
        return <Agents data={data} openSettings={() => navigate('settings')} />;
      case 'marketplace':
        return <Marketplace data={data} />;
      case 'automations':
        return <Automations data={data} />;
      case 'worktrees':
        return (
          <Worktrees
            data={data}
            openFiles={files}
            open={open}
            openTerminal={() => navigate('terminal')}
          />
        );
      case 'files':
        return <Files key={tab.key} data={data} task={task} request={fileRequests[tab.key]} />;
      case 'terminal':
        return <Terminal data={data} />;
      case 'budget':
        return <Budget data={data} open={open} />;
      case 'settings':
        return <Settings key={settingsVisit} data={data} />;
    }
  }

  return (
    <div
      className={`shell ${railExpanded || peek ? 'rail-expanded' : ''} ${peek && !railExpanded ? 'peek' : ''} ${peek === 'closing' ? 'peek-closing' : ''} ${menuOpen ? 'menu-open' : ''} ${draggingSplit ? 'resizing-split' : ''}`}
    >
      <a href="#workspace" className="skip-link">
        Ir para o conteúdo
      </a>

      <header className="menubar">
        <button
          type="button"
          className="icon-button menu-toggle"
          aria-label="Abrir navegação"
          aria-expanded={menuOpen}
          onClick={() => setMenuOpen(true)}
        >
          <Menu size={18} />
        </button>
        <button className="brand" onClick={() => navigate('home')} aria-label="WaveOS · início">
          <span className="brand-mark">
            <WaveMark size={19} />
          </span>
          <strong>
            Wave<span>OS</span>
          </strong>
        </button>
        <span className="menubar-divider" />
        <button
          type="button"
          className="project-chip project-chip-button"
          onClick={() => setProjectsOpen(true)}
          title="Gerenciar e importar projetos"
        >
          <FolderGit2 size={14} />
          <span>{data?.project.name ?? 'Projeto local'}</span>
          <span className="local-label">Local</span>
          <ChevronDown size={13} />
        </button>
        {data && data.profiles.length > 0 && (
          <select
            className="project-chip"
            aria-label="Perfil ativo"
            value={data.active_profile}
            onChange={event => {
              void api(`profiles/${encodeURIComponent(event.target.value)}/activate`, 'POST');
            }}
          >
            {data.profiles.map(profile => (
              <option key={profile.id} value={profile.id}>
                {profile.name}
              </option>
            ))}
          </select>
        )}
        <nav className="app-menus" aria-label="Menus do aplicativo">
          <button onClick={() => setPlanning(true)}>Planejar</button>
        </nav>
        <span className="spacer" />
        <span className={`live-state ${connected ? 'online' : ''}`}>
          <i />
          {connected
            ? running > 0
              ? `${running} em curso`
              : 'Conectado'
            : data
              ? 'Reconectando…'
              : 'Conectando…'}
        </span>
        <button
          className={`attention-button ${needs ? 'has-attention' : ''}`}
          aria-label={`${needs} decisões pendentes`}
          title="Decisões pendentes"
          onClick={() => navigate('sessions')}
        >
          <Bell size={17} />
          {needs > 0 && <span>{needs}</span>}
        </button>
        <button
          type="button"
          className="icon-button"
          aria-label={theme === 'dark' ? 'Usar tema claro' : 'Usar tema escuro'}
          title={theme === 'dark' ? 'Usar tema claro' : 'Usar tema escuro'}
          onClick={() => setTheme(previous => (previous === 'dark' ? 'light' : 'dark'))}
        >
          {theme === 'dark' ? <Sun size={16} /> : <Moon size={16} />}
        </button>
        <button
          type="button"
          className="command-button"
          onClick={openPalette}
          aria-label="Buscar comandos e tarefas"
        >
          <Search size={15} />
          <kbd>⌘ K</kbd>
        </button>
        <button
          type="button"
          className="icon-button person-crest-button"
          aria-label={`Abrir Você · ${me.name}`}
          title={me.name}
          onClick={() => {
            setSettingsVisit(previous => previous + 1);
            navigate('settings');
          }}
        >
          <PersonCrest me={me} size={26} />
        </button>
      </header>
      {menuOpen && (
        <button
          type="button"
          className="menu-backdrop"
          aria-label="Fechar navegação"
          onClick={() => setMenuOpen(false)}
        />
      )}

      <aside
        className="dock"
        onKeyDown={event => {
          if (event.key !== 'Escape') return;
          setMenuOpen(false);
          closePeek();
        }}
        onPointerEnter={() => {
          if (peek === 'closing') openPeek();
        }}
        onPointerLeave={closePeek}
      >
        <div className="dock-head">
          <button
            type="button"
            className="icon-button dock-collapse"
            aria-label={railExpanded ? 'Recolher navegação' : 'Expandir navegação'}
            onPointerEnter={event => {
              if (!railExpanded && event.pointerType === 'mouse') openPeek();
            }}
            onClick={() => {
              clearTimeout(peekTimer.current);
              setPeek(false);
              if (inSessionDetail) {
                setSessionRailOverride({ key: active.key, expanded: !railExpanded });
              } else {
                setRailPreference(previous => !previous);
              }
            }}
          >
            {railExpanded ? <PanelLeftClose size={17} /> : <PanelLeftOpen size={17} />}
          </button>
        </div>
        <nav className="dock-primary" aria-label="Navegação principal">
          {navGroups.map(group => (
            <div className="dock-group" key={group.label}>
              <p className="dock-caption dock-label">{group.label}</p>
              {group.views.map(navButton)}
            </div>
          ))}
        </nav>
        <div className="dock-bottom">{navButton('settings')}</div>
      </aside>

      <main className={`desktop ${showTabStrip ? '' : 'no-tabs'}`} id="workspace">
        {showTabStrip && (
          <div className="tab-strip">
            <div
              ref={tabsRef}
              className={`tabs ${tabFade.left ? 'fade-left' : ''} ${tabFade.right ? 'fade-right' : ''}`}
              role="tablist"
              aria-label="Abas abertas"
              onScroll={syncTabFade}
              onKeyDown={event => {
                if (
                  !['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key) ||
                  (event.target as HTMLElement).getAttribute('role') !== 'tab'
                ) {
                  return;
                }
                event.preventDefault();
                const tabs = Array.from(
                  event.currentTarget.querySelectorAll<HTMLButtonElement>('[role="tab"]')
                );
                const current = tabs.indexOf(event.target as HTMLButtonElement);
                const index =
                  event.key === 'Home'
                    ? 0
                    : event.key === 'End'
                      ? tabs.length - 1
                      : (current + (event.key === 'ArrowRight' ? 1 : -1) + tabs.length) %
                        tabs.length;
                tabs[index]?.click();
                tabs[index]?.focus();
              }}
            >
              {layout.tabs.map(tab => {
                const Icon =
                  tab.task && tab.view === 'sessions'
                    ? MessageSquare
                    : (views.find(view => view.id === tab.view)?.icon ?? Home);
                return (
                  <div
                    className={`desktop-tab ${active.key === tab.key ? 'active' : ''}`}
                    key={tab.key}
                  >
                    <button
                      role="tab"
                      id={`tab-${tab.key}`}
                      tabIndex={active.key === tab.key ? 0 : -1}
                      aria-selected={active.key === tab.key}
                      aria-controls={`panel-${tab.key}`}
                      title={tab.title}
                      onClick={() => {
                        setSessionRailOverride(null);
                        setLayout(previous => ({ ...previous, active: tab.key }));
                      }}
                    >
                      <Icon size={14} />
                      <span>{tab.title}</span>
                    </button>
                    <button
                      className="close-tab"
                      aria-label={`Fechar aba ${tab.title}`}
                      onClick={() => closeTab(tab.key)}
                    >
                      <X size={12} />
                    </button>
                  </div>
                );
              })}
            </div>
            <div className="tab-strip-actions">
              <button
                className="new-tab"
                aria-label="Abrir aplicativo ou tarefa"
                title="Abrir aplicativo ou tarefa"
                onClick={openPalette}
              >
                <Plus size={15} />
              </button>
              <button
                className={`split-control ${layout.split ? 'active' : ''}`}
                onClick={toggleSplit}
                aria-label={layout.split ? 'Fechar divisão' : 'Dividir painéis'}
                title="Dividir painéis"
              >
                <SplitSquareHorizontal size={16} />
              </button>
            </div>
          </div>
        )}

        {error && data && <ErrorBox message={error} />}

        <div
          className={`window-stage ${secondary ? 'split' : ''}`}
          id="window-content"
          ref={stageRef}
        >
          {layout.tabs.map(tab => {
            const isPrimary = tab.key === active.key;
            const isSecondary = tab.key === secondary?.key;
            const paneStyle = secondary
              ? { flex: isPrimary ? `0 0 ${splitRatio}%` : '1 1 0%' }
              : undefined;
            return (
              <section
                className={`app-window ${isPrimary ? 'focused' : ''}`}
                key={tab.key}
                role={showTabStrip ? 'tabpanel' : undefined}
                id={`panel-${tab.key}`}
                aria-labelledby={showTabStrip ? `tab-${tab.key}` : undefined}
                aria-label={showTabStrip ? undefined : tab.title}
                hidden={!isPrimary && !isSecondary}
                style={paneStyle}
              >
                {secondary && (isPrimary || isSecondary) && (
                  <header className="window-head">
                    <div className="window-title">
                      <span className="window-dot" />
                      <span>{tab.task && tab.view === 'sessions' ? 'Sessão' : tab.title}</span>
                      {data && <small>{data.project.name}</small>}
                    </div>
                    <span className="spacer" />
                    {tab.view === 'home' && (
                      <button className="window-action" onClick={() => setPlanning(true)}>
                        <Sparkles size={13} />
                        Planejar
                      </button>
                    )}
                    <button
                      className="window-close"
                      aria-label={`Fechar ${tab.title}`}
                      onClick={() =>
                        isSecondary
                          ? setLayout(previous => ({ ...previous, split: false }))
                          : closeTab(tab.key)
                      }
                    >
                      <X size={15} />
                    </button>
                  </header>
                )}
                <div className="window-content">{surface(tab, isPrimary || isSecondary)}</div>
              </section>
            );
          })}

          {secondary && (
            <div
              className={`split-resizer ${draggingSplit ? 'dragging' : ''}`}
              role="separator"
              aria-orientation="vertical"
              aria-label="Redimensionar painéis"
              aria-valuemin={25}
              aria-valuemax={75}
              aria-valuenow={Math.round(splitRatio)}
              tabIndex={0}
              onPointerDown={event => {
                event.preventDefault();
                setDraggingSplit(true);
              }}
              onDoubleClick={() => setSplitRatio(50)}
              onKeyDown={event => {
                if (event.key === 'ArrowLeft') {
                  event.preventDefault();
                  setSplitRatio(previous => Math.max(25, previous - 5));
                } else if (event.key === 'ArrowRight') {
                  event.preventDefault();
                  setSplitRatio(previous => Math.min(75, previous + 5));
                } else if (event.key === 'Enter' || event.key === ' ') {
                  event.preventDefault();
                  setSplitRatio(50);
                }
              }}
            >
              <span />
            </div>
          )}
        </div>
      </main>

      {palette && (
        <Dialog title="Ir para…" onClose={() => setPalette(false)}>
          <div className="palette-search">
            <Search size={18} />
            <input
              autoFocus
              aria-label="Buscar comandos e tarefas"
              placeholder="Busque aplicativos e tarefas…"
              value={search}
              onChange={event => {
                setSearch(event.target.value);
                setPaletteIndex(0);
              }}
              onKeyDown={event => {
                if (!paletteActions.length) return;
                if (event.key === 'ArrowDown') {
                  event.preventDefault();
                  setPaletteIndex(previous => (previous + 1) % paletteActions.length);
                } else if (event.key === 'ArrowUp') {
                  event.preventDefault();
                  setPaletteIndex(
                    previous => (previous - 1 + paletteActions.length) % paletteActions.length
                  );
                } else if (event.key === 'Enter') {
                  event.preventDefault();
                  paletteActions[safePaletteIndex]?.run();
                }
              }}
            />
          </div>
          <div className="palette-results" role="listbox" aria-label="Resultados da busca">
            {paletteActions.some(item => item.group === 'app') && (
              <p className="eyebrow">Aplicativos</p>
            )}
            {paletteActions.map((item, index) => {
              const showTasksHeader =
                item.group === 'task' &&
                (index === 0 || paletteActions[index - 1]?.group !== 'task');
              const Icon = item.icon;
              return (
                <div key={item.key}>
                  {showTasksHeader && <p className="eyebrow">Tarefas</p>}
                  <button
                    role="option"
                    aria-selected={index === safePaletteIndex}
                    className={index === safePaletteIndex ? 'active' : ''}
                    onMouseEnter={() => setPaletteIndex(index)}
                    onClick={item.run}
                  >
                    <Icon size={16} />
                    <span>{item.label}</span>
                    {item.meta && <small>{item.meta}</small>}
                    {item.shortcut && <kbd>{item.shortcut}</kbd>}
                  </button>
                </div>
              );
            })}
            {!paletteActions.length && <p className="empty-table">Nenhum resultado encontrado.</p>}
          </div>
        </Dialog>
      )}

      {data && (creating || editing) && (
        <TaskForm
          key={editing?.id ?? 'new'}
          data={data}
          task={editing ?? undefined}
          seed={seed ?? undefined}
          onClose={() => {
            setCreating(false);
            setEditing(null);
            setSeed(null);
          }}
          onCreated={open}
        />
      )}

      {data && planning && <PlanDialog close={() => setPlanning(false)} />}
      {projectsOpen && (
        <ProjectsDialog
          onClose={() => setProjectsOpen(false)}
          onActivated={() => {
            setLayout({ tabs: [firstTab], active: 'home', split: false });
            setProjectsOpen(false);
          }}
        />
      )}
      <ToastHost />
    </div>
  );
}

interface RegisteredProject {
  id: string;
  name: string;
  path: string;
  exists: boolean;
}

function ProjectsDialog({
  onClose,
  onActivated,
}: {
  onClose: () => void;
  onActivated: () => void;
}) {
  const [refresh, setRefresh] = useState(0);
  const [activating, setActivating] = useState<string | null>(null);
  const { data, error } = useResource<{ projects: RegisteredProject[]; active_path: string }>(
    `projects?r=${refresh}`
  );
  const projects = data?.projects ?? [];

  async function activate(project: RegisteredProject) {
    setActivating(project.id);
    try {
      await api(`projects/${encodeURIComponent(project.id)}/activate`, 'POST');
      toast(`Projeto ativo: ${project.name}`, 'success');
      onActivated();
    } catch (err) {
      toast(err instanceof Error ? err.message : String(err), 'error');
    } finally {
      setActivating(null);
    }
  }

  async function remove(project: RegisteredProject) {
    try {
      await api(`projects/${encodeURIComponent(project.id)}`, 'DELETE');
      setRefresh(n => n + 1);
      toast(`Projeto "${project.name}" removido do registro`, 'success');
    } catch (err) {
      toast(err instanceof Error ? err.message : String(err), 'error');
    }
  }

  return (
    <Dialog title="Projetos" onClose={onClose} wide>
      <div className="padded-panel">
        <p className="panel-lead">
          Gerencie repositórios Git registrados em{' '}
          <code className="md-inline-code">~/.waveos/projects.json</code> ou importe um novo projeto
          local.
        </p>
        <ErrorBox message={error} />
        {!data && !error ? (
          <Loading />
        ) : (
          <div className="instance-list">
            {projects.map(project => {
              const isActive = project.path === data?.active_path;
              return (
                <div className="instance-row" key={project.id}>
                  <div className="grow">
                    <strong>{project.name}</strong>
                    <p className="instance-meta mono break">{project.path}</p>
                  </div>
                  {isActive ? (
                    <span className="connection-pill configured">
                      <i />
                      Ativo
                    </span>
                  ) : (
                    <div className="inline-actions">
                      {project.exists ? (
                        <Button
                          tone="primary"
                          disabled={activating === project.id}
                          onClick={() => void activate(project)}
                        >
                          {activating === project.id ? 'Abrindo…' : 'Abrir'}
                        </Button>
                      ) : (
                        <span className="muted">Ausente</span>
                      )}
                      <Button
                        tone="danger quiet"
                        icon={Trash2}
                        title="Remover do registro"
                        disabled={activating !== null}
                        onClick={() => void remove(project)}
                      />
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </div>
      <AsyncForm
        label="Importar projeto"
        icon={FolderPlus}
        submit={async form => {
          const path = String(form.get('path') ?? '');
          const name = String(form.get('name') ?? '');
          const created = await api<RegisteredProject>('projects', 'POST', {
            path,
            name: name.trim() ? name.trim() : null,
          });
          setRefresh(n => n + 1);
          toast(`Projeto "${created.name}" importado e inicializado`, 'success');
        }}
      >
        <Field label="Caminho do repositório Git" hint="Ex.: ~/www/meu-projeto (deve conter .git).">
          <input name="path" required className="mono" placeholder="/Users/voce/www/meu-projeto" />
        </Field>
        <Field label="Nome (opcional)" hint="Se vazio, usa o nome da pasta.">
          <input name="name" placeholder="Meu projeto" />
        </Field>
      </AsyncForm>
    </Dialog>
  );
}
