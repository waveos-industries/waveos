import { useState } from 'react';
import { api } from '../api/api';
import { Button, ErrorBox, Field } from '../components/components';
import type { Agent, ChildSummary, HandoffPreview } from '../types';

export function Delegation({
  runId,
  sessionId,
  agents,
}: {
  runId: string;
  sessionId: string | null;
  agents: Agent[];
}) {
  const [children, setChildren] = useState<ChildSummary | null>(null);
  const [preview, setPreview] = useState<HandoffPreview | null>(null);
  const [agent, setAgent] = useState(agents[0]?.id ?? '');
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  async function act(work: () => Promise<void>) {
    setError(null);
    try {
      await work();
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    }
  }
  return (
    <div>
      <ErrorBox message={error} />
      <Button
        onClick={() =>
          void act(async () => setChildren(await api<ChildSummary>(`runs/${runId}/children`)))
        }
      >
        Subtarefas delegadas
      </Button>
      {children &&
        (children.children.length ? (
          <>
            <ul>
              {children.children.map(child => (
                <li key={child.task_id}>
                  {child.title} · {child.state}
                  {child.completed ? '' : ' · pendente'}
                </li>
              ))}
            </ul>
            {children.pending > 0 && (
              <Button
                tone="danger quiet"
                onClick={() => {
                  if (window.confirm('Cancelar as subtarefas e impedir novas delegações?'))
                    void act(async () =>
                      setChildren(await api<ChildSummary>(`runs/${runId}/children/cancel`, 'POST'))
                    );
                }}
              >
                Cancelar subtarefas
              </Button>
            )}
          </>
        ) : (
          <p className="muted">Nenhuma subtarefa.</p>
        ))}
      {sessionId && agents.length > 0 && (
        <>
          <Field label="Transferir para o agente">
            <select
              value={agent}
              onChange={event => {
                setAgent(event.target.value);
                setPreview(null);
              }}
            >
              {agents.map(item => (
                <option key={item.id} value={item.id}>
                  {item.name}
                </option>
              ))}
            </select>
          </Field>
          <Button
            onClick={() =>
              void act(async () => {
                setMessage(null);
                setPreview(
                  await api<HandoffPreview>(`sessions/${sessionId}/handoff`, 'POST', {
                    agent_id: agent,
                  })
                );
              })
            }
          >
            Preparar transferência
          </Button>
        </>
      )}
      {preview && (
        <>
          <p className="muted">
            Sem retomada nativa: o contexto é reenviado em uma conversa nova. Aprovações pendentes
            não são transferidas ({preview.unresolved_approvals.length}).
          </p>
          <pre className="mono">{preview.context}</pre>
          <Button
            tone="primary"
            onClick={() =>
              void act(async () => {
                await api(`handoffs/${preview.digest}/confirm`, 'POST');
                setPreview(null);
                setMessage('Transferência confirmada. Aprove ou execute a tarefa para continuar.');
              })
            }
          >
            Confirmar transferência
          </Button>
        </>
      )}
      {message && <p>{message}</p>}
    </div>
  );
}
