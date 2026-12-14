import { useEffect, useState } from 'react';
import { History } from 'lucide-react';
import { api, useResource } from '../api/api';
import { Button, Empty, ErrorBox, Loading } from '../components/components';
import { canHandoff, clockTime, localTime, runOutcome, turnStatus, usd } from '../utils/model';
import type { Agent, RunHistory, TaskState, TurnPage } from '../types';
import { Delegation } from './delegation';

export function Runs({
  taskId,
  taskState,
  agents,
}: {
  taskId: string;
  taskState: TaskState;
  agents: Agent[];
}) {
  const { data, error } = useResource<RunHistory>(`tasks/${encodeURIComponent(taskId)}/runs`, 2000);
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, []);
  if (!data) return error ? <ErrorBox message={error} /> : <Loading />;
  if (!data.runs.length)
    return (
      <Empty icon={History} title="Nenhuma execução registrada">
        Cada execução iniciada desta tarefa aparece aqui. Execuções anteriores à atualização não têm
        histórico separado.
      </Empty>
    );
  return (
    <>
      {[...data.runs].reverse().map(({ run, session, usage, lease, health }, index) => (
        <details key={run.id} className="evidence" open={index === 0}>
          <summary>
            <History size={16} />
            <span>{localTime(run.started_at)}</span>
            <span className="spacer" />
            <span>{runOutcome(run.outcome)}</span>
          </summary>
          <div>
            <code className="break">{run.id}</code>
            <p className="muted">
              Consumo medido: {usd(usage.reduce((total, entry) => total + entry.cost_micros, 0))} ·{' '}
              {usage.reduce((total, entry) => total + entry.tokens, 0).toLocaleString('pt-BR')}{' '}
              tokens
            </p>
            {lease && (
              <p className="muted">
                Responsável {lease.owner_id} · geração {lease.generation} · último sinal{' '}
                {clockTime(lease.heartbeat_at)} · expira {clockTime(lease.expires_at)}
              </p>
            )}
            {health?.provider_event_at && (
              <p className="muted">
                Última atividade do agente: {clockTime(health.provider_event_at)}
              </p>
            )}
            {health?.warning && <ErrorBox message={health.warning} />}
            {run.status === 'active' && lease && lease.expires_at < now && (
              <Button
                onClick={() =>
                  void api('recover', 'POST').catch(error => window.alert(error.message))
                }
              >
                Reconciliar execuções interrompidas
              </Button>
            )}
            {session ? (
              <>
                <p className="muted">
                  Conversa {session.id} ·{' '}
                  {session.resume_mode === 'native'
                    ? 'o agente anuncia retomada nativa'
                    : 'sem retomada nativa'}
                  {session.parent_session_id ? ` · bifurcada de ${session.parent_session_id}` : ''}
                </p>
                <Turns sessionId={session.id} />
              </>
            ) : (
              <p className="muted">Esta execução não abriu uma conversa.</p>
            )}
            {index === 0 && (
              <Delegation
                sessionId={
                  run.status === 'active' || !canHandoff(taskState) ? null : (session?.id ?? null)
                }
                agents={agents}
              />
            )}
          </div>
        </details>
      ))}
    </>
  );
}

function Turns({ sessionId }: { sessionId: string }) {
  const [after, setAfter] = useState(0);
  const { data, error } = useResource<TurnPage>(
    `sessions/${encodeURIComponent(sessionId)}/turns?after=${after}&limit=20`,
    3000
  );
  if (!data) return error ? <ErrorBox message={error} /> : <Loading />;
  return (
    <>
      {data.turns.map(turn => (
        <details key={turn.id}>
          <summary>
            Turno {turn.ordinal} · {turnStatus(turn.status)}
          </summary>
          <pre>{turn.input}</pre>
        </details>
      ))}
      {after > 0 && <Button onClick={() => setAfter(0)}>Voltar ao início</Button>}
      {data.next !== null && (
        <Button onClick={() => setAfter(data.next ?? 0)}>Próximos turnos</Button>
      )}
    </>
  );
}
