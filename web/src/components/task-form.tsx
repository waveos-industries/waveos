import { api } from '../api/api';
import { AsyncForm, Dialog, Field } from './components';
import { command } from '../utils/model';
import type { Snapshot, Task } from '../types';

export function TaskForm({
  data,
  task,
  seed,
  onClose,
  onCreated,
}: {
  data: Snapshot;
  task?: Task;
  seed?: Task;
  onClose: () => void;
  onCreated: (task: Task) => void;
}) {
  const initial = task ?? seed;
  return (
    <Dialog title={task ? 'Editar tarefa' : 'Nova tarefa'} onClose={onClose} wide>
      <AsyncForm
        label={task ? 'Salvar alterações' : 'Criar tarefa'}
        tone="accent"
        cancel={onClose}
        submit={async form => {
          const title = String(form.get('title')).trim();
          const input = {
            title,
            prompt: String(form.get('prompt')).trim() || title,
            verify: command(String(form.get('verify'))),
            mode: String(form.get('mode')),
            priority: String(form.get('priority') || 'medium'),
            tier: form.get('tier') === 'auto' ? null : form.get('tier'),
            agent: form.get('agent') || null,
            context: String(form.get('context'))
              .split('\n')
              .map(s => s.trim())
              .filter(Boolean),
            sections: initial?.sections ?? [],
            dependencies: form.getAll('dependencies'),
            cost_ceiling_micros: Math.round(Number(form.get('budget')) * 1_000_000),
            token_budget: Number(form.get('tokens')),
            require_red: form.get('red') === 'on',
          };
          const result = await api<Task>(
            task ? `tasks/${task.id}` : 'tasks',
            task ? 'PUT' : 'POST',
            input
          );
          onCreated(result);
          onClose();
        }}
      >
        <Field label="O que precisa ser feito?">
          <input
            name="title"
            autoFocus
            required
            placeholder="Ex.: implementar autenticação com Google"
            defaultValue={initial?.title}
          />
        </Field>
        <Field label="Instruções e critérios de aceite">
          <textarea
            name="prompt"
            rows={4}
            placeholder="Descreva o resultado esperado e como verificar o trabalho."
            defaultValue={initial?.prompt}
          />
        </Field>
        <Field
          label="Comando de verificação"
          hint="Lista de argumentos. Para usar shell, inclua explicitamente sh e -c."
        >
          <input
            name="verify"
            required
            className="mono"
            defaultValue={JSON.stringify(task?.verify ?? ['cargo', 'test'])}
          />
        </Field>
        <div className="form-grid">
          <Field label="Workspace">
            <select name="mode" defaultValue={initial?.mode ?? data.config.workspace.default_mode}>
              <option value="branch">Branch atual</option>
              <option value="worktree">Worktree isolada</option>
            </select>
          </Field>
          <Field label="Prioridade">
            <select name="priority" defaultValue={initial?.priority ?? 'medium'}>
              <option value="low">Baixa</option>
              <option value="medium">Média</option>
              <option value="high">Alta</option>
              <option value="urgent">Urgente</option>
            </select>
          </Field>
          <Field label="Roteamento">
            <select name="tier" defaultValue={initial?.tier ?? 'auto'}>
              <option value="auto">Automático</option>
              <option value="fast">Fast tier</option>
              <option value="deep">Deep tier</option>
            </select>
          </Field>
          <Field label="Orçamento (USD)">
            <input
              name="budget"
              type="number"
              min="0"
              step="0.01"
              required
              defaultValue={
                (task?.cost_ceiling_micros ?? data.config.policy.cost_ceiling_micros) / 1_000_000
              }
            />
          </Field>
          <Field label="Limite de tokens">
            <input
              name="tokens"
              type="number"
              min="1"
              required
              defaultValue={initial?.token_budget ?? data.config.policy.token_budget}
            />
          </Field>
        </div>
        <Field label="Agente específico">
          <select name="agent" defaultValue={initial?.agent ?? ''}>
            <option value="">Usar o modelo do tier</option>
            {data.agents.map(agent => (
              <option key={agent.id} value={agent.id}>
                {agent.name}
              </option>
            ))}
          </select>
        </Field>
        <Field
          label="Arquivos de contexto"
          hint="Um caminho relativo por linha. O conteúdo é enviado ao agente selecionado."
        >
          <textarea
            name="context"
            rows={2}
            className="mono"
            placeholder="src/lib.rs"
            defaultValue={initial?.adrs.join('\n')}
          />
        </Field>
        {data.tasks.some(t => t.id !== task?.id) && (
          <Field label="Dependências">
            <select
              name="dependencies"
              multiple
              defaultValue={task?.dependencies ?? (seed ? [seed.id] : [])}
            >
              {data.tasks
                .filter(t => t.id !== task?.id)
                .map(t => (
                  <option key={t.id} value={t.id}>
                    {t.title}
                  </option>
                ))}
            </select>
          </Field>
        )}
        <label className="check">
          <input
            type="checkbox"
            name="red"
            defaultChecked={initial?.require_red ?? data.config.policy.require_red}
          />
          <span>Exigir que a verificação falhe antes da implementação</span>
        </label>
      </AsyncForm>
    </Dialog>
  );
}
