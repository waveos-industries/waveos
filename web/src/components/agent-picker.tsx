import { useEffect, useRef, useState } from 'react';
import { Check, ChevronDown, Search, Settings } from 'lucide-react';
import { useResource } from '../api/api';
import type { Model, RuntimePreset, Snapshot, Tier } from '../types';

export const INSTRUCTIONS_LIMIT_BYTES = 16_384;

export function instructionsByteLength(text: string): number {
  return new TextEncoder().encode(text).length;
}

export function slugifyAgentName(name: string): string {
  return fold(name)
    .replace(/[^a-z0-9_-]+/g, '-')
    .replace(/-+/g, '-')
    .replace(/^-+|-+$/g, '');
}

export async function readInstructionsFile(
  file: File
): Promise<{ text: string; suggestedName: string }> {
  const bytes = await file.arrayBuffer();
  let text: string;
  try {
    text = new TextDecoder('utf-8', { fatal: true }).decode(bytes);
  } catch {
    throw new Error('O arquivo não é um texto UTF-8.');
  }
  if (!text.trim()) {
    throw new Error('O arquivo está vazio.');
  }
  const size = instructionsByteLength(text);
  if (size > INSTRUCTIONS_LIMIT_BYTES) {
    throw new Error(
      `Arquivo muito grande: ${size} bytes (limite de ${INSTRUCTIONS_LIMIT_BYTES} bytes).`
    );
  }
  return { text, suggestedName: file.name.replace(/\.(md|markdown)$/i, '') };
}

export const FEATURED_PRESETS = ['claude', 'codex', 'antigravity'];

export type AgentSelection =
  | { kind: 'auto' }
  | { kind: 'tier'; tier: Tier }
  | { kind: 'agent'; id: string; label: string };

export interface PickerItem {
  key: string;
  label: string;
  meta: string;
  selection?: AgentSelection;
  preset?: RuntimePreset;
}

export interface PickerGroups {
  direct: PickerItem[];
  presets: PickerItem[];
  agents: PickerItem[];
}

const TIER_LABELS: Record<Tier, string> = { fast: 'Fast tier', deep: 'Deep tier' };

function fold(text: string): string {
  return text.normalize('NFD').replace(/[̀-ͯ]/g, '').toLowerCase();
}

function modelMeta(model: Model, presets: RuntimePreset[]): string {
  return (
    model.name ||
    presets.find(preset => preset.id === model.runtime)?.name ||
    (model.transport === 'openai' ? 'API' : 'CLI · ACP')
  );
}

export function orderPresets(presets: RuntimePreset[]): RuntimePreset[] {
  const featured = FEATURED_PRESETS.flatMap(id => presets.filter(p => p.id === id).slice(0, 1));
  return [...featured, ...presets.filter(p => !FEATURED_PRESETS.includes(p.id))];
}

export function sameSelection(a: AgentSelection, b: AgentSelection): boolean {
  if (a.kind !== b.kind) return false;
  if (a.kind === 'tier' && b.kind === 'tier') return a.tier === b.tier;
  if (a.kind === 'agent' && b.kind === 'agent') return a.id === b.id;
  return true;
}

export function selectionLabel(value: AgentSelection): string {
  if (value.kind === 'auto') return 'Automático';
  if (value.kind === 'tier') return TIER_LABELS[value.tier];
  return value.label;
}

export function buildPickerGroups(
  data: Snapshot,
  presets: RuntimePreset[],
  query: string
): PickerGroups {
  const direct: PickerItem[] = [
    {
      key: 'auto',
      label: 'Automático',
      meta: 'Escolhe o tier',
      selection: { kind: 'auto' },
    },
    ...(['fast', 'deep'] as const).map(tier => ({
      key: `tier:${tier}`,
      label: TIER_LABELS[tier],
      meta: modelMeta(data.config.models[tier], presets),
      selection: { kind: 'tier', tier } as AgentSelection,
    })),
  ];
  const clis = orderPresets(presets).map(preset => ({
    key: `preset:${preset.id}`,
    label: preset.name,
    meta: preset.pi?.default_model || 'CLI · ACP',
    preset,
  }));
  const agents = data.agents.map(agent => ({
    key: `agent:${agent.id}`,
    label: agent.name,
    meta: modelMeta(agent.model, presets),
    selection: { kind: 'agent', id: agent.id, label: agent.name } as AgentSelection,
  }));
  const needle = fold(query.trim());
  const keep = (item: PickerItem) => !needle || fold(`${item.label} ${item.meta}`).includes(needle);
  return {
    direct: direct.filter(keep),
    presets: clis.filter(keep),
    agents: agents.filter(keep),
  };
}

export function AgentPicker({
  data,
  value,
  onChange,
  onManageAgents,
}: {
  data: Snapshot;
  value: AgentSelection;
  onChange: (selection: AgentSelection) => void;
  onManageAgents: () => void;
}) {
  const runtimes = useResource<RuntimePreset[]>('runtimes');
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const rootRef = useRef<HTMLDivElement>(null);
  const chipRef = useRef<HTMLButtonElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const groups = buildPickerGroups(data, runtimes.data ?? [], query);
  const empty =
    Boolean(runtimes.data) &&
    !groups.direct.length &&
    !groups.presets.length &&
    !groups.agents.length;
  const currentMeta =
    value.kind === 'agent'
      ? buildPickerGroups(data, runtimes.data ?? [], '').agents.find(
          item => item.selection && sameSelection(item.selection, value)
        )?.meta
      : undefined;

  useEffect(() => {
    if (!open) return;
    searchRef.current?.focus();
    function onPointerDown(event: MouseEvent) {
      if (!rootRef.current?.contains(event.target as Node)) setOpen(false);
    }
    document.addEventListener('mousedown', onPointerDown);
    return () => document.removeEventListener('mousedown', onPointerDown);
  }, [open]);

  function close() {
    setOpen(false);
    setQuery('');
  }

  function choose(selection: AgentSelection) {
    onChange(selection);
    close();
  }

  function renderItem(item: PickerItem) {
    const selected = Boolean(item.selection && sameSelection(item.selection, value));
    return (
      <button
        key={item.key}
        type="button"
        className="agent-picker-item"
        aria-current={selected ? 'true' : undefined}
        disabled={!item.selection}
        onClick={() => item.selection && choose(item.selection)}
      >
        <span className="agent-picker-name">{item.label}</span>
        <span className="agent-picker-meta">{item.meta}</span>
        {selected && <Check size={14} aria-hidden="true" />}
      </button>
    );
  }

  return (
    <div className="agent-picker" ref={rootRef}>
      <button
        ref={chipRef}
        type="button"
        className="agent-picker-chip"
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => (open ? close() : setOpen(true))}
      >
        <span>{selectionLabel(value)}</span>
        {currentMeta && <span className="agent-picker-meta">{currentMeta}</span>}
        <ChevronDown size={13} aria-hidden="true" />
      </button>
      {open && (
        <div
          className="agent-picker-pop"
          role="dialog"
          aria-label="Escolher agente"
          onKeyDown={event => {
            if (event.key !== 'Escape') return;
            event.preventDefault();
            event.stopPropagation();
            close();
            chipRef.current?.focus();
          }}
        >
          <label className="agent-picker-search">
            <Search size={14} aria-hidden="true" />
            <input
              ref={searchRef}
              type="search"
              aria-label="Buscar agente ou CLI"
              placeholder="Buscar agente ou CLI"
              value={query}
              onChange={event => setQuery(event.target.value)}
              onKeyDown={event => {
                if (event.key === 'Enter') event.preventDefault();
              }}
            />
          </label>
          <div className="agent-picker-list">
            {groups.direct.map(renderItem)}
            {(!runtimes.data || groups.presets.length > 0) && (
              <div className="agent-picker-heading">CLI</div>
            )}
            {runtimes.data ? (
              groups.presets.map(renderItem)
            ) : (
              <div className="agent-picker-note">{runtimes.error ?? 'Carregando CLIs…'}</div>
            )}
            {groups.agents.length > 0 && (
              <>
                <div className="agent-picker-heading">Agentes personalizados</div>
                {groups.agents.map(renderItem)}
              </>
            )}
            {empty && <div className="agent-picker-note">Nenhum agente encontrado.</div>}
          </div>
          <div className="agent-picker-foot">
            <button
              type="button"
              className="agent-picker-item"
              onClick={() => {
                close();
                onManageAgents();
              }}
            >
              <Settings size={14} aria-hidden="true" />
              <span className="agent-picker-name">Gerenciar agentes</span>
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
