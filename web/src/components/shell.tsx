import { useEffect, useRef, useState } from 'react';
import { RotateCcw } from 'lucide-react';
import { FitAddon } from '@xterm/addon-fit';
import { WebglAddon } from '@xterm/addon-webgl';
import { Terminal as Xterm, type ITheme } from '@xterm/xterm';
import '@xterm/xterm/css/xterm.css';
import { Button } from './components';
import { blockedNotice, terminalPath } from '../utils/model';

interface View {
  state: 'connecting' | 'open' | 'closed';
  opened: boolean;
  notice: string;
}

interface Session {
  host: HTMLDivElement;
  term: Xterm;
  fit: FitAddon;
  view: View;
  listener: ((view: View) => void) | null;
  dispose: () => void;
}

const sessions = new Map<string, Session>();
const FONT_SIZE = 12.5;

function theme(): ITheme {
  const style = getComputedStyle(document.documentElement);
  const token = (name: string) => style.getPropertyValue(name).trim();
  const light = document.documentElement.dataset.theme === 'light';
  const blue = light ? '#2563eb' : '#7aa2f7';
  const magenta = light ? '#9333ea' : '#c099ff';
  const cyan = light ? '#0e7490' : '#6ad4e0';
  return {
    background: token('--rail'),
    foreground: token('--fg'),
    cursor: token('--brand'),
    cursorAccent: token('--brand-ink'),
    selectionBackground: light ? '#c7d2fe' : '#3b4261',
    black: light ? '#d4d4d8' : '#3f3f46',
    red: token('--destructive'),
    green: token('--success'),
    yellow: token('--attn'),
    blue,
    magenta,
    cyan,
    white: light ? '#52525b' : '#d4d4d8',
    brightBlack: token('--subtle'),
    brightRed: token('--destructive'),
    brightGreen: token('--success'),
    brightYellow: token('--attn'),
    brightBlue: blue,
    brightMagenta: magenta,
    brightCyan: cyan,
    brightWhite: token('--fg-strong'),
  };
}

function drawSymbols(term: Xterm) {
  try {
    const renderer = new WebglAddon();
    renderer.onContextLoss(() => renderer.dispose());
    term.loadAddon(renderer);
  } catch {
    return;
  }
}

function createSession(task: string): Session {
  const host = document.createElement('div');
  host.className = 'pty-host';
  const fontFamily = getComputedStyle(document.documentElement).getPropertyValue('--font-mono');
  const term = new Xterm({
    fontFamily,
    fontSize: FONT_SIZE,
    lineHeight: 1.3,
    cursorBlink: true,
    scrollback: 5000,
    minimumContrastRatio: 4.5,
    theme: theme(),
  });
  const fit = new FitAddon();
  term.loadAddon(fit);
  term.attachCustomKeyEventHandler(event => !(event.ctrlKey && event.code === 'Backquote'));

  const scheme = window.location.protocol === 'https:' ? 'wss' : 'ws';
  const socket = new WebSocket(`${scheme}://${window.location.host}${terminalPath(task)}`);
  socket.binaryType = 'arraybuffer';
  const encoder = new TextEncoder();

  const session: Session = {
    host,
    term,
    fit,
    view: { state: 'connecting', opened: false, notice: '' },
    listener: null,
    dispose: () => {
      socket.onclose = null;
      socket.close();
      term.dispose();
      host.remove();
    },
  };
  function update(change: Partial<View>) {
    session.view = { ...session.view, ...change };
    session.listener?.(session.view);
  }
  function resize() {
    if (socket.readyState === WebSocket.OPEN)
      socket.send(JSON.stringify({ cols: term.cols, rows: term.rows }));
  }

  socket.onopen = () => {
    update({ state: 'open', opened: true });
    resize();
  };
  socket.onmessage = event => {
    if (typeof event.data === 'string') {
      update({ notice: blockedNotice(event.data) ?? '' });
      return;
    }
    if (session.view.notice) update({ notice: '' });
    term.write(new Uint8Array(event.data as ArrayBuffer));
  };
  socket.onclose = () => update({ state: 'closed' });
  term.onData(data => {
    if (socket.readyState === WebSocket.OPEN) socket.send(encoder.encode(data));
  });
  term.onResize(resize);
  return session;
}

export function Shell({
  project,
  task,
  cwd,
  docked = false,
  scope,
}: {
  project: string;
  task: string;
  cwd: string;
  docked?: boolean;
  scope?: string;
}) {
  const screenRef = useRef<HTMLDivElement>(null);
  const [generation, setGeneration] = useState(0);
  const [view, setView] = useState<View>({ state: 'connecting', opened: false, notice: '' });
  const key = `${project}:${scope ?? (docked ? 'dock' : 'tab')}:${task}`;

  useEffect(() => {
    const screen = screenRef.current;
    if (!screen) return;
    let session = sessions.get(key);
    if (!session) {
      session = createSession(task);
      sessions.set(key, session);
    }
    const { host, term, fit } = session;
    session.listener = setView;
    setView(session.view);
    screen.append(host);

    let active = true;
    const refit = () => {
      if (active && term.element && host.clientHeight > 0) fit.fit();
    };
    void document.fonts.load(`${FONT_SIZE}px "Spline Sans Mono"`).then(() => {
      if (!active) return;
      if (!term.element) {
        term.open(host);
        drawSymbols(term);
      }
      term.options.theme = theme();
      refit();
      term.focus();
    });
    const sizes = new ResizeObserver(refit);
    sizes.observe(screen);
    const themes = new MutationObserver(() => {
      term.options.theme = theme();
    });
    themes.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ['data-theme', 'data-accent'],
    });

    const mounted = session;
    return () => {
      active = false;
      sizes.disconnect();
      themes.disconnect();
      mounted.listener = null;
      host.remove();
      if (mounted.view.state === 'closed' && !mounted.view.opened) {
        mounted.dispose();
        sessions.delete(key);
      }
    };
  }, [key, task, generation]);

  function restart() {
    sessions.get(key)?.dispose();
    sessions.delete(key);
    setGeneration(value => value + 1);
  }

  const failed = view.state === 'closed' && !view.opened;

  return (
    <div className={`shell-surface ${docked ? 'docked' : ''}`}>
      <div className="shell-screen" ref={screenRef} />
      <div className="shell-status">
        <span title={cwd}>{cwd}</span>
        {view.notice && <span className="shell-failed">{view.notice}</span>}
        {failed && (
          <span className="shell-failed">
            Não foi possível abrir o terminal. Verifique se há agentes em execução.
          </span>
        )}
        {view.state === 'closed' && !failed && <span>sessão encerrada</span>}
        {view.state === 'connecting' && <span>conectando…</span>}
        <Button icon={RotateCcw} onClick={restart}>
          Reiniciar
        </Button>
      </div>
    </div>
  );
}
