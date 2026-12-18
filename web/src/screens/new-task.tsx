import { useEffect, useRef, useState, type FormEvent } from 'react';
import {
  ArrowLeft,
  ChevronDown,
  ChevronRight,
  CornerDownLeft,
  FolderGit2,
  Plus,
} from 'lucide-react';
import { api } from '../api/api';
import { AgentPicker, type AgentSelection } from '../components/agent-picker';
import { Button, ErrorBox, Field } from '../components/components';
import { command } from '../utils/model';
import type { Snapshot, Task } from '../types';

export type TaskCreateDestination = 'session' | 'tasks' | 'home';

function initialSelection(initial: Task | undefined, data: Snapshot): AgentSelection {
  if (initial?.agent) {
    const label = data.agents.find(agent => agent.id === initial.agent)?.name ?? initial.agent;
    return { kind: 'agent', id: initial.agent, label };
  }
  if (initial?.tier) return { kind: 'tier', tier: initial.tier };
  return { kind: 'auto' };
}

export function NewTaskPage({
  data,
  task,
  seed,
  onClose,
  onCreated,
  onManageAgents,
}: {
  data: Snapshot;
  task?: Task;
  seed?: Task;
  onClose: () => void;
  onCreated: (task: Task, destination?: TaskCreateDestination) => void;
  onManageAgents: () => void;
}) {
  const initial = task ?? seed;
  const isEditing = Boolean(task);
  const [advancedOpen, setAdvancedOpen] = useState(Boolean(task ?? seed));
  const [destMenuOpen, setDestMenuOpen] = useState(false);
  const [selection, setSelection] = useState<AgentSelection>(() => initialSelection(initial, data));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const formRef = useRef<HTMLFormElement>(null);
  const contextRef = useRef<HTMLTextAreaElement>(null);
  const destinationRef = useRef<TaskCreateDestination>('session');

  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (event.key !== 'Escape') return;
      if (destMenuOpen) {
        event.preventDefault();
        setDestMenuOpen(false);
        return;
      }
      const target = event.target as HTMLElement | null;
      const tag = target?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
      event.preventDefault();
      onClose();
    }
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [destMenuOpen, onClose]);

  async function submitForm(formElement: HTMLFormElement) {
    setBusy(true);
    setError(null);
    try {
      const form = new FormData(formElement);
      const title = String(form.get('title') ?? '').trim();
      if (!title) {
        setError('Informe o que precisa ser feito.');
        setBusy(false);
        return;
      }
      const promptRaw = String(form.get('prompt') ?? '').trim();
      const input = {
        title,
        prompt: promptRaw || title,
        verify: command(String(form.get('verify') ?? '')),
        mode: String(form.get('mode') ?? data.config.workspace.default_mode),
        priority: String(form.get('priority') || 'medium'),
        tier: selection.kind === 'tier' ? selection.tier : null,
        agent: selection.kind === 'agent' ? selection.id : null,
        context: String(form.get('context') ?? '')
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
      onCreated(result, destinationRef.current);
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
      destinationRef.current = 'session';
    }
  }

  function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (event.target !== event.currentTarget) return;
    void submitForm(event.currentTarget);
  }

  function triggerDestination(destination: TaskCreateDestination) {
    destinationRef.current = destination;
    setDestMenuOpen(false);
    formRef.current?.requestSubmit();
  }

  function openContextField() {
    setAdvancedOpen(true);
    requestAnimationFrame(() => {
      contextRef.current?.focus();
    });
  }

  return (
    <div className="new-task-page">
      <div className="new-task-wrap">
        <div className="new-task-topbar">
          <button type="button" className="new-task-back" onClick={onClose}>
            <ArrowLeft size={15} />
            <span>Voltar</span>
          </button>
          <button
            type="button"
            className="new-task-project"
            disabled
            aria-label={`Projeto ${data.project.name}`}
          >
            <FolderGit2 size={14} />
            <span>{data.project.name}</span>
            <ChevronDown size={13} />
          </button>
        </div>

        <form ref={formRef} className="new-task-form" onSubmit={handleSubmit}>
          <div className="new-task-card">
            {isEditing ? (
              <>
                <input
                  name="title"
                  className="new-task-title-input"
                  autoFocus
                  required
                  aria-label="Título da tarefa"
                  placeholder="Ex.: implementar autenticação com Google"
                  defaultValue={initial?.title}
                />
                <textarea
                  name="prompt"
                  className="new-task-prompt"
                  rows={4}
                  aria-label="Instruções e critérios de aceite"
                  placeholder={`O que você quer fazer em ${data.project.name}?`}
                  defaultValue={initial?.prompt}
                />
              </>
            ) : (
              <textarea
                name="title"
                className="new-task-prompt"
                rows={4}
                autoFocus
                required
                aria-label="O que precisa ser feito?"
                placeholder={`O que você quer fazer em ${data.project.name}?`}
                defaultValue={initial?.title}
                onKeyDown={event => {
                  if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) {
                    event.preventDefault();
                    destinationRef.current = 'session';
                    formRef.current?.requestSubmit();
                  }
                }}
              />
            )}

            <div className="new-task-footer">
              <div className="new-task-footer-left">
                <AgentPicker
                  data={data}
                  value={selection}
                  onChange={setSelection}
                  onManageAgents={onManageAgents}
                />
                <button
                  type="button"
                  className="icon-button new-task-attach"
                  aria-label="Adicionar arquivos de contexto"
                  title="Arquivos de contexto"
                  onClick={openContextField}
                >
                  <Plus size={15} />
                </button>
              </div>

              <div className="new-task-footer-right">
                <Button onClick={onClose} disabled={busy}>
                  Cancelar
                </Button>
                {isEditing ? (
                  <Button type="submit" tone="primary" disabled={busy}>
                    {busy ? 'Salvando…' : 'Salvar alterações'}
                  </Button>
                ) : (
                  <div className="new-task-split">
                    <button
                      type="submit"
                      className="button primary new-task-submit"
                      disabled={busy}
                      onClick={() => {
                        destinationRef.current = 'session';
                      }}
                    >
                      <span>{busy ? 'Criando…' : 'Criar tarefa'}</span>
                      <CornerDownLeft size={14} />
                    </button>
                    <button
                      type="button"
                      className="button primary new-task-split-toggle"
                      aria-label="Criar em…"
                      aria-expanded={destMenuOpen}
                      aria-haspopup="menu"
                      disabled={busy}
                      onClick={() => setDestMenuOpen(open => !open)}
                    >
                      <ChevronDown size={14} />
                    </button>
                    {destMenuOpen && (
                      <div className="new-task-split-menu" role="menu" aria-label="Criar em">
                        <button
                          type="button"
                          role="menuitem"
                          onClick={() => triggerDestination('tasks')}
                        >
                          Criar em Tarefas
                        </button>
                        <button
                          type="button"
                          role="menuitem"
                          onClick={() => triggerDestination('home')}
                        >
                          Criar em Início
                        </button>
                      </div>
                    )}
                  </div>
                )}
              </div>
            </div>
          </div>

          <ErrorBox message={error} />

          <div className="new-task-advanced">
            <button
              type="button"
              className="new-task-advanced-toggle"
              aria-expanded={advancedOpen}
              onClick={() => setAdvancedOpen(open => !open)}
            >
              {advancedOpen ? <ChevronDown size={15} /> : <ChevronRight size={15} />}
              <span>Opções avançadas</span>
            </button>

            <div className="new-task-advanced-body" hidden={!advancedOpen}>
              {!isEditing && (
                <Field label="Instruções e critérios de aceite">
                  <textarea
                    name="prompt"
                    rows={4}
                    placeholder="Descreva o resultado esperado e como verificar o trabalho."
                    defaultValue={initial?.prompt}
                  />
                </Field>
              )}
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
                  <select
                    name="mode"
                    defaultValue={initial?.mode ?? data.config.workspace.default_mode}
                  >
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
                <Field label="Orçamento (USD)">
                  <input
                    name="budget"
                    type="number"
                    min="0"
                    step="0.01"
                    required
                    defaultValue={
                      (task?.cost_ceiling_micros ?? data.config.policy.cost_ceiling_micros) /
                      1_000_000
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
              <Field
                label="Arquivos de contexto"
                hint="Um caminho relativo por linha. O conteúdo é enviado ao agente selecionado."
              >
                <textarea
                  ref={contextRef}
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
            </div>
          </div>
        </form>
      </div>
    </div>
  );
}
