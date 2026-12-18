import { useResource } from '../api/api';
import { compactTokens } from '../utils/format';
import { usd } from '../utils/model';
import { contextUsage, mcpCount, stripRuntime, visibleWindows, windowLabel } from '../utils/strip';
import type { Event, RuntimePreset, Snapshot, Task, UsageSnapshot } from '../types';

function DotMeter({ percent }: { percent: number }) {
  return (
    <span className="dot-meter" aria-hidden="true">
      <i style={{ width: `${percent}%` }} />
    </span>
  );
}

function ProviderLimits({ runtime }: { runtime: string }) {
  const usage = useResource<UsageSnapshot>(`runtimes/${runtime}/usage`);
  const windows = visibleWindows(usage.data?.windows ?? []);
  if (!windows.length) return null;
  return (
    <div className="status-strip-cell">
      <span className="status-strip-label">Limites</span>
      <span className="status-strip-row">
        {windows.map(window => (
          <span
            key={window.id}
            className="status-strip-window"
            role="img"
            aria-label={`Limite de ${windowLabel(window)}: ${window.percent}% usado`}
          >
            <span className="status-strip-muted">{windowLabel(window)}</span>
            <DotMeter percent={window.percent} />
            <span className="mono">{window.percent}%</span>
          </span>
        ))}
      </span>
    </div>
  );
}

export function StatusStrip({
  task,
  events,
  data,
}: {
  task: Task;
  events: Event[];
  data: Snapshot;
}) {
  const runtime = stripRuntime(task, data);
  const presets = useResource<RuntimePreset[]>('runtimes', 0, Boolean(runtime));
  const provider = presets.data?.find(preset => preset.id === runtime)?.name;
  const context = contextUsage(events);
  const mcps = mcpCount(events);

  return (
    <div className="status-strip" role="region" aria-label="Resumo de consumo da tarefa">
      <div className="status-strip-cell">
        <span className="status-strip-label">Contexto</span>
        {context ? (
          <span className="status-strip-row">
            <DotMeter percent={context.percent} />
            <span className="mono">
              {compactTokens(context.used)} / {compactTokens(context.size)}
            </span>
            <span className="mono">{context.percent}%</span>
          </span>
        ) : (
          <span className="status-strip-row status-strip-muted">Sem dados ainda</span>
        )}
      </div>
      <div className="status-strip-cell">
        <span className="status-strip-label">Uso</span>
        <span className="status-strip-row">
          <span className="mono">{compactTokens(task.used_tokens)}</span>
          <span className="mono">{usd(task.spent_micros)}</span>
          <span className="status-strip-muted mono">de {usd(task.cost_ceiling_micros)}</span>
        </span>
      </div>
      {mcps !== null && (
        <div className="status-strip-cell">
          <span className="status-strip-label">MCPs</span>
          <span className="status-strip-row mono">{mcps}</span>
        </div>
      )}
      {runtime && <ProviderLimits key={runtime} runtime={runtime} />}
      {provider && (
        <div className="status-strip-cell">
          <span className="status-strip-label">Agente</span>
          <span className="status-strip-row">{provider}</span>
        </div>
      )}
    </div>
  );
}
