import { useRef, useState } from 'react';
import { ArrowUpRight, Cpu, Plus, Save, ShieldCheck, Trash2, Upload } from 'lucide-react';
import { api, useResource } from '../api/api';
import {
  AsyncForm,
  Button,
  ConfirmDialog,
  Dialog,
  Field,
  PageHead,
  toast,
  LineItem,
} from '../components/components';
import { readInstructionsFile } from '../components/agent-picker';
import { Avatar } from '../components/avatar';
import { Wave, buildWave, useActivity, useNow, type Activity } from '../components/wave';
import {
  agentState,
  agentWork,
  command,
  instanceAgents,
  isPaused,
  references,
  type AgentState,
} from '../utils/model';
import type {
  Agent,
  AgentInstance,
  Model,
  RuntimePreset,
  Snapshot,
  Task,
  TaskState,
  Tier,
} from '../types';
import { Instances } from './instances';

export function allAgents(data: Snapshot): Agent[] {
  return [
    {
      id: 'fast',
      name: 'Fast tier',
      description: 'Resumos, status, documentação e tarefas mecânicas.',
      tier: 'fast',
      model: data.config.models.fast,
    },
    {
      id: 'deep',
      name: 'Deep tier',
      description: 'Implementação, arquitetura e investigação de problemas.',
      tier: 'deep',
      model: data.config.models.deep,
    },
    ...data.agents,
  ];
}

export function ready(model: Model) {
  return model.transport === 'acp'
    ? model.command.length > 0 || Boolean(model.runtime)
    : Boolean(
        model.name &&
        model.endpoint &&
        model.input_micros_per_million &&
        model.output_micros_per_million
      );
}

const WEEK = 7 * 24 * 60 * 60 * 1000;
const BUCKETS = 28;
const waveStates: Record<AgentState, TaskState> = {
  working: 'InProgress',
  needs: 'NeedsYou',
  resting: 'Canceled',
  paused: 'Canceled',
};

function AgentCard({
  agent,
  tasks,
  paused,
  activity,
  now,
  edit,
}: {
  agent: Agent;
  tasks: Task[];
  paused: boolean;
  activity: Activity;
  now: number;
  edit: () => void;
}) {
  const work = agentWork(agent, tasks);
  const state = agentState(agent, tasks, paused);
  const points = work.tasks.flatMap(task => (activity[task.id] ?? []).map(event => event.at));
  const doing = work.current
    ? `${state === 'needs' ? 'Sua vez' : 'Em curso'}: ${work.current.title}`
    : state === 'paused'
      ? 'Pausado'
      : 'Descansando';
  return (
    <button className="agent-card" onClick={edit}>
      <div className="agent-card-top">
        <Avatar id={agent.id} state={state} size={48} />
        <div className="agent-title">
          <h2>{agent.name}</h2>
          <span className={`agent-doing agent-doing-${state}`}>{doing}</span>
        </div>
        <ArrowUpRight size={14} />
      </div>
      <p>{agent.description || 'Agente personalizado para suas tarefas.'}</p>
      <div className="agent-model">
        <Cpu size={14} />
        <span>
          {agent.model.name ||
            (agent.model.transport === 'acp' ? 'Modelo padrão do agente' : 'Modelo não definido')}
        </span>
        <span className={`connection-pill ${ready(agent.model) ? 'configured' : ''}`}>
          <i />
          {ready(agent.model) ? 'Configurado' : 'Configurar'}
        </span>
      </div>
      <footer>
        <span>{agent.model.transport === 'acp' ? 'CLI · ACP' : 'API · HTTP'}</span>
        <span>{agent.tier === 'fast' ? 'Fast tier' : 'Deep tier'}</span>
        {agent.revision && <span>Revisão {agent.revision}</span>}
      </footer>
      <Wave values={buildWave(points, now - WEEK, now, BUCKETS)} state={waveStates[state]} />
    </button>
  );
}

export function Agents({ data, openSettings }: { data: Snapshot; openSettings: () => void }) {
  const [editing, setEditing] = useState<Agent | null>(null);
  const agents = allAgents(data);
  const [since] = useState(() => new Date(Date.now() - WEEK).toISOString());
  const activity = useActivity(since);
  const now = useNow();
  const { data: instances } = useResource<AgentInstance[]>('instances', 3000);

  return (
    <div className="page-content">
      <PageHead eyebrow="Quem executa cada tipo de trabalho" title="Agentes">
        <Button
          tone="primary"
          icon={Plus}
          onClick={() =>
            setEditing({
              id: `agent-${crypto.randomUUID().slice(0, 8)}`,
              name: '',
              description: '',
              tier: 'deep',
              model: { ...data.config.models.deep },
            })
          }
        >
          Novo agente
        </Button>
      </PageHead>
      <div className="agent-grid">
        {agents.map(agent => (
          <AgentCard
            key={agent.id}
            agent={agent}
            tasks={data.tasks}
            paused={isPaused(agent.id, instances ?? [])}
            activity={activity}
            now={now}
            edit={() => setEditing(agent)}
          />
        ))}
      </div>
      <LineItem
        icon={ShieldCheck}
        title={
          data.config.policy.strict_budget
            ? 'Orçamento estrito ativado'
            : 'Execução ACP com contabilidade consultiva'
        }
        detail={
          data.config.policy.strict_budget
            ? 'Chamadas HTTP reservam orçamento antes da execução. ACP exige desativar o modo estrito nas configurações, pois o protocolo não garante um teto financeiro.'
            : 'Para agentes ACP, tokens e gastos não são medidos pelo WaveOS. O timeout e o limite de tentativas permanecem ativos.'
        }
      >
        <Button onClick={openSettings}>Abrir configurações</Button>
      </LineItem>
      <Instances agents={instanceAgents(agents)} />
      {editing && <AgentForm data={data} agent={editing} close={() => setEditing(null)} />}
    </div>
  );
}

export function AgentForm({
  data,
  agent,
  close,
}: {
  data: Snapshot;
  agent: Agent;
  close: () => void;
}) {
  const [transport, setTransport] = useState(agent.model.transport);
  const [launch, setLaunch] = useState(JSON.stringify(agent.model.command));
  const [runtime, setRuntime] = useState(agent.model.runtime ?? '');
  const presets = useResource<RuntimePreset[]>('runtimes').data ?? [];
  const selected = presets.find(preset => preset.id === runtime);
  const [models, setModels] = useState<{ id: string; name: string; current: boolean }[]>([]);
  const [discovering, setDiscovering] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const predefined = agent.id === 'fast' || agent.id === 'deep';
  const nameRef = useRef<HTMLInputElement>(null);
  const instructionsRef = useRef<HTMLTextAreaElement>(null);
  const fileRef = useRef<HTMLInputElement>(null);

  async function attach(file: File | undefined) {
    if (!file) return;
    try {
      const result = await readInstructionsFile(file);
      if (instructionsRef.current) instructionsRef.current.value = result.text;
      const nameInput = nameRef.current;
      if (nameInput && !agent.name && !nameInput.value.trim() && result.suggestedName) {
        nameInput.value = result.suggestedName;
      }
    } catch (error) {
      toast(error instanceof Error ? error.message : String(error), 'error');
    }
  }

  return (
    <>
      <Dialog title={agent.name || 'Novo agente'} onClose={close} wide>
        <AsyncForm
          label="Salvar agente"
          icon={Save}
          submit={async form => {
            const model: Model = {
              transport,
              name: String(form.get('model') ?? ''),
              runtime: transport === 'acp' ? runtime : '',
              command:
                transport === 'acp'
                  ? runtime
                    ? []
                    : command(String(form.get('command')))
                  : agent.model.command,
              endpoint:
                transport === 'openai' ? String(form.get('endpoint')) : agent.model.endpoint,
              api_key_env: String(form.get('api_key_env') ?? agent.model.api_key_env),
              input_micros_per_million:
                transport === 'openai'
                  ? Math.round(Number(form.get('input_price')) * 1_000_000)
                  : agent.model.input_micros_per_million,
              output_micros_per_million:
                transport === 'openai'
                  ? Math.round(Number(form.get('output_price')) * 1_000_000)
                  : agent.model.output_micros_per_million,
              max_output_tokens: Number(form.get('max_output')),
            };
            const behavior = predefined
              ? {}
              : {
                  instructions: String(form.get('instructions') ?? ''),
                  skills: references(String(form.get('skills') ?? '')),
                  mcp_servers: references(String(form.get('mcp_servers') ?? '')),
                  connections: references(String(form.get('connections') ?? '')),
                  limits: {
                    max_attempts: Number(form.get('max_attempts')) || null,
                    timeout_secs: agent.limits?.timeout_secs ?? null,
                  },
                };
            if (transport === 'acp' && form.get('advisory') === 'on') {
              await api('config', 'PUT', {
                ...data.config,
                policy: { ...data.config.policy, strict_budget: false },
              });
            }
            await api(`agents/${agent.id}`, 'PUT', {
              ...agent,
              ...behavior,
              name: predefined ? agent.name : String(form.get('name')),
              description: String(form.get('description') ?? agent.description),
              tier: predefined ? agent.tier : (form.get('tier') as Tier),
              model,
            });
            toast('Agente salvo', 'success');
            close();
          }}
        >
          {!predefined && (
            <>
              <Field label="Nome">
                <input
                  name="name"
                  ref={nameRef}
                  autoFocus
                  required
                  defaultValue={agent.name}
                  placeholder="Ex.: Engenheiro de backend"
                />
              </Field>
              <Field label="Descrição">
                <input name="description" defaultValue={agent.description} />
              </Field>
              <Field label="Tier">
                <select name="tier" defaultValue={agent.tier}>
                  <option value="deep">Deep tier</option>
                  <option value="fast">Fast tier</option>
                </select>
              </Field>
            </>
          )}
          <Field label="Conexão">
            <select
              value={transport}
              onChange={event => setTransport(event.target.value as Model['transport'])}
            >
              <option value="acp">CLI via Agent Client Protocol</option>
              <option value="openai">API compatível com Chat Completions</option>
            </select>
          </Field>
          {transport === 'acp' && data.config.policy.strict_budget && (
            <label className="setting-switch">
              <span>
                <strong>Permitir execução sem teto de gasto</strong>
                <small>
                  Agentes de CLI são recusados no modo de orçamento estrito. Marcar desativa esse
                  modo para o projeto; o gasto deles não é limitado pelo WaveOS.
                </small>
              </span>
              <input type="checkbox" name="advisory" role="switch" />
            </label>
          )}
          {transport === 'acp' ? (
            <>
              <Field label="Adaptador">
                <select
                  value={runtime || 'custom'}
                  onChange={event =>
                    setRuntime(event.target.value === 'custom' ? '' : event.target.value)
                  }
                >
                  <option value="custom">Comando personalizado</option>
                  {presets.map(preset => (
                    <option key={preset.id} value={preset.id}>
                      {preset.name}
                    </option>
                  ))}
                </select>
              </Field>
              {selected ? (
                <Field
                  label="Execução"
                  hint={`Faça login uma vez com "${selected.login_hint}". O ambiente do agente é filtrado${
                    selected.pass_env.length
                      ? `; variáveis repassadas: ${selected.pass_env.join(', ')}`
                      : ''
                  }.`}
                >
                  <input className="mono" readOnly value={JSON.stringify(selected.command)} />
                </Field>
              ) : (
                <Field
                  label="Comando do agente"
                  hint="Os modelos prontos usam npx e podem baixar o adaptador. A CLI nativa deve estar instalada e autenticada."
                >
                  <input
                    className="mono"
                    name="command"
                    required
                    value={launch}
                    onChange={event => setLaunch(event.target.value)}
                    placeholder='["/caminho/do/agente-acp"]'
                  />
                </Field>
              )}
              <Field
                label="Modelo"
                hint={
                  selected?.pi
                    ? `Deixe vazio para usar ${selected.pi.default_model}. A chave vem da variável ${selected.pi.api_key_env}.`
                    : 'Deixe vazio para usar o padrão da CLI. A troca de modelo exige suporte do agente.'
                }
              >
                <input name="model" defaultValue={agent.model.name} list="runtime-models" />
                <datalist id="runtime-models">
                  {models.map(model => (
                    <option key={model.id} value={model.id}>
                      {model.name}
                    </option>
                  ))}
                </datalist>
                {runtime && (
                  <Button
                    disabled={discovering}
                    onClick={() => {
                      setDiscovering(true);
                      api<{ id: string; name: string; current: boolean }[]>(
                        `runtimes/${runtime}/models`
                      )
                        .then(setModels)
                        .catch(error =>
                          toast(error instanceof Error ? error.message : 'Falha ao listar modelos')
                        )
                        .finally(() => setDiscovering(false));
                    }}
                  >
                    {discovering ? 'Consultando...' : 'Listar modelos do agente'}
                  </Button>
                )}
              </Field>
            </>
          ) : (
            <>
              <Field label="Modelo">
                <input
                  name="model"
                  required
                  defaultValue={agent.model.name}
                  placeholder="Identificador disponibilizado pelo provedor"
                />
              </Field>
              <Field label="Endpoint completo">
                <input
                  name="endpoint"
                  type="url"
                  required
                  defaultValue={agent.model.endpoint}
                  placeholder="https://provedor.example/v1/chat/completions"
                />
              </Field>
              <Field
                label="Variável da credencial"
                hint="Informe o nome da variável de ambiente. Não cole a chave aqui."
              >
                <input name="api_key_env" required defaultValue={agent.model.api_key_env} />
              </Field>
              <div className="form-grid">
                <Field label="Input · USD por milhão">
                  <input
                    name="input_price"
                    type="number"
                    step="0.000001"
                    min="0.000001"
                    required
                    defaultValue={agent.model.input_micros_per_million / 1_000_000 || ''}
                  />
                </Field>
                <Field label="Output · USD por milhão">
                  <input
                    name="output_price"
                    type="number"
                    step="0.000001"
                    min="0.000001"
                    required
                    defaultValue={agent.model.output_micros_per_million / 1_000_000 || ''}
                  />
                </Field>
              </div>
            </>
          )}
          {!predefined && (
            <>
              <Field
                label="Instruções"
                hint="Orientam o comportamento do agente. Não são uma barreira de segurança."
              >
                <textarea
                  name="instructions"
                  ref={instructionsRef}
                  rows={4}
                  defaultValue={agent.instructions ?? ''}
                />
                <input
                  ref={fileRef}
                  type="file"
                  hidden
                  accept=".md,.markdown,text/markdown"
                  onChange={event => {
                    const input = event.currentTarget;
                    void attach(input.files?.[0]).then(() => {
                      input.value = '';
                    });
                  }}
                />
                <Button icon={Upload} onClick={() => fileRef.current?.click()}>
                  Anexar .md
                </Button>
              </Field>
              <Field
                label="Skills"
                hint="extensão/skill separadas por vírgula. Vazio usa todas as habilitadas."
              >
                <input
                  className="mono"
                  name="skills"
                  defaultValue={agent.skills?.join(', ') ?? ''}
                />
              </Field>
              <Field
                label="Servidores MCP"
                hint="extensão-servidor separados por vírgula. Vazio usa todos os habilitados."
              >
                <input
                  className="mono"
                  name="mcp_servers"
                  defaultValue={agent.mcp_servers?.join(', ') ?? ''}
                />
              </Field>
              <Field
                label="Conexões"
                hint="Contas liberadas para este agente, separadas por vírgula."
              >
                <input
                  className="mono"
                  name="connections"
                  defaultValue={agent.connections?.join(', ') ?? ''}
                />
              </Field>
              <Field label="Máximo de tentativas" hint="Nunca ultrapassa o limite do projeto.">
                <input
                  name="max_attempts"
                  type="number"
                  min="1"
                  defaultValue={agent.limits?.max_attempts ?? ''}
                />
              </Field>
            </>
          )}
          <Field label="Máximo de tokens de saída">
            <input
              name="max_output"
              type="number"
              min="1"
              required
              defaultValue={agent.model.max_output_tokens}
            />
          </Field>
          {!predefined && data.agents.some(item => item.id === agent.id) && (
            <Button tone="danger quiet" icon={Trash2} onClick={() => setConfirmDelete(true)}>
              Excluir agente
            </Button>
          )}
        </AsyncForm>
      </Dialog>

      {confirmDelete && (
        <ConfirmDialog
          title="Excluir agente"
          message={`Excluir o perfil de agente "${agent.name || agent.id}"?`}
          confirmLabel="Excluir"
          tone="danger"
          onConfirm={async () => {
            try {
              await api(`agents/${agent.id}`, 'DELETE');
              toast('Agente excluído', 'success');
              close();
            } catch (err) {
              toast(err instanceof Error ? err.message : String(err), 'error');
            }
          }}
          onClose={() => setConfirmDelete(false)}
        />
      )}
    </>
  );
}
