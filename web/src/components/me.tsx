import { createContext, useContext, useEffect, useMemo, useState, type ReactNode } from 'react';
import { api } from '../api/api';
import type { Accent, Me, MeInput } from '../types';
import { Avatar } from './avatar';
import { ErrorBox, Loading, WaveMark } from './components';

export const accents = [
  ['orange', 'Laranja Coral', '#f96324'],
  ['emerald', 'Verde Esmeralda', '#10b981'],
  ['teal', 'Verde-Água (Teal)', '#14b8a6'],
] as const satisfies readonly (readonly [Accent, string, string])[];

type MeState = { me: Me | null; save: (input: MeInput) => Promise<void> };

const MeContext = createContext<MeState | null>(null);

export function MeProvider({ children }: { children: ReactNode }) {
  const [state, setState] = useState<{ loaded: boolean; me: Me | null; error: string | null }>({
    loaded: false,
    me: null,
    error: null,
  });
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    const controller = new AbortController();
    api<{ me: Me | null }>('me', 'GET', undefined, controller.signal).then(
      ({ me }) => setState({ loaded: true, me, error: null }),
      (error: unknown) => {
        if (!controller.signal.aborted)
          setState(previous => ({
            ...previous,
            error: error instanceof Error ? error.message : 'Falha na conexão',
          }));
      }
    );
    return () => controller.abort();
  }, [attempt]);

  const value = useMemo<MeState>(
    () => ({
      me: state.me,
      save: async input => {
        const { me } = await api<{ me: Me }>('me', 'PUT', input);
        setState({ loaded: true, me, error: null });
      },
    }),
    [state.me]
  );

  if (!state.loaded)
    return (
      <div className="startup">
        <span className="startup-mark">
          <WaveMark size={36} />
        </span>
        <h1>WaveOS</h1>
        {state.error ? (
          <>
            <ErrorBox message={state.error} />
            <button
              type="button"
              className="button primary"
              onClick={() => {
                setState(previous => ({ ...previous, error: null }));
                setAttempt(previous => previous + 1);
              }}
            >
              Tentar de novo
            </button>
          </>
        ) : (
          <Loading />
        )}
      </div>
    );

  return <MeContext value={value}>{children}</MeContext>;
}

export function useMeState(): MeState {
  const state = useContext(MeContext);
  if (!state) throw new Error('Perfil indisponível fora do MeProvider');
  return state;
}

export function useMe(): { me: Me; save: MeState['save'] } {
  const { me, save } = useMeState();
  if (!me) throw new Error('Perfil ainda não definido');
  return { me, save };
}

export function storedAccent(): Accent {
  const saved = typeof localStorage === 'undefined' ? null : localStorage.getItem('waveos.accent');
  return saved === 'emerald' || saved === 'teal' ? saved : 'orange';
}

function accentColor(accent: Accent): string {
  return accents.find(([id]) => id === accent)?.[2] ?? accents[0][2];
}

export function PersonCrest({ me, size = 40 }: { me: Pick<Me, 'name' | 'accent'>; size?: number }) {
  return (
    <Avatar
      id={me.name.trim() || 'WaveOS'}
      state="working"
      size={size}
      color={accentColor(me.accent)}
      label={me.name.trim() || 'Sua crista'}
    />
  );
}
