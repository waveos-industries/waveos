import type { AgentState } from '../utils/model';

const colors = ['#e86f3a', '#5aa9e6', '#63d39a', '#b79cf0', '#e8b93a', '#e8708f'];
const crests = [
  'M5 34C6 20 10 8 22 5c9-2 16 6 13 13-1-4-5-6-8-4 9 4 11 12 7 20Z',
  'M6 34C3 17 12 6 24 6c8 0 13 5 12 11-1-4-6-5-8-2 8 3 9 11 6 19Z',
];
const labels: Record<AgentState, string> = {
  working: 'Trabalhando',
  needs: 'Sua vez',
  resting: 'Descansando',
  paused: 'Pausado',
};

export function Avatar({
  id,
  state,
  size = 40,
  color,
  label,
}: {
  id: string;
  state: AgentState;
  size?: number;
  color?: string;
  label?: string;
}) {
  const seed = [...id].reduce(
    (hash, char) => Math.imul(hash ^ char.charCodeAt(0), 16777619) >>> 0,
    2166136261
  );
  return (
    <svg
      className={`avatar avatar-${state}`}
      viewBox="0 0 40 40"
      width={size}
      height={size}
      role="img"
      aria-label={label ?? labels[state]}
    >
      <g className="avatar-body">
        <path
          d={crests[Math.floor(seed / colors.length) % crests.length]}
          fill={color ?? colors[seed % colors.length]}
        />
        <circle className="avatar-eye" cx="15" cy="21" r="3.2" />
        <circle className="avatar-eye" cx="25" cy="21" r="3.2" />
        <path className="avatar-mouth" d={state === 'needs' ? 'M17 28h6' : 'M14 28q3 3 6 0t6 0'} />
      </g>
      {state === 'needs' && <circle className="avatar-ping" cx="35" cy="6" r="5" />}
    </svg>
  );
}
