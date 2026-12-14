import { useState } from 'react';
import { api } from '../api/api';
import { Button, ErrorBox, Field } from '../components/components';
import type { Agent, HandoffPreview } from '../types';
import { chosenAgent } from '../utils/model';

export function Delegation({ sessionId, agents }: { sessionId: string | null; agents: Agent[] }) {
  const [preview, setPreview] = useState<HandoffPreview | null>(null);
  const [chosen, setAgent] = useState('');
  const agent = chosenAgent(agents, chosen);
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
