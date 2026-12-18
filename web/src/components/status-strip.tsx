import { compactTokens } from '../utils/format';
import { usd } from '../utils/model';
import type { Task } from '../types';

export function StatusStrip({ task }: { task: Task }) {
  const pct =
    task.token_budget > 0
      ? Math.min(100, Math.round((task.used_tokens / task.token_budget) * 100))
      : 0;

  return (
    <div className="status-strip" role="region" aria-label="Resumo de consumo da tarefa">
      <div className="status-strip-item">
        <span className="status-strip-label">Contexto</span>
        <span className="status-strip-value mono">
          {compactTokens(task.used_tokens)} / {compactTokens(task.token_budget)} · {pct}%
        </span>
        <span className="status-strip-bar" aria-hidden="true">
          <i style={{ width: `${pct}%` }} />
        </span>
      </div>
      <div className="status-strip-item">
        <span className="status-strip-label">Uso</span>
        <span className="status-strip-value mono">
          {compactTokens(task.used_tokens)} · {usd(task.spent_micros)}
        </span>
      </div>
      <div className="status-strip-item">
        <span className="status-strip-label">Tentativas</span>
        <span className="status-strip-value mono">Tentativas {task.attempts}</span>
      </div>
      <div className="status-strip-item">
        <span className="status-strip-label">Teto</span>
        <span className="status-strip-value mono">Teto {usd(task.cost_ceiling_micros)}</span>
      </div>
    </div>
  );
}
