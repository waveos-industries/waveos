import { useEffect, useRef, useState, useId, type ReactNode, type FormEvent } from 'react';
import { AlertCircle, Check, ChevronRight, LoaderCircle, Plus, X, type LucideIcon } from 'lucide-react';
import { stateNames, usd } from './model';
import type { Task } from './types';

export function Button({ children, onClick, tone = '', disabled, type = 'button', icon: Icon, title }: { children?: ReactNode; onClick?: () => void; tone?: string; disabled?: boolean; type?: 'button' | 'submit'; icon?: LucideIcon; title?: string }) {
  return <button type={type} className={`button ${tone}`} onClick={onClick} disabled={disabled} title={title} aria-label={title}>{Icon && <Icon size={15} />}{children}</button>;
}
export function IconButton({ icon: Icon, label, onClick }: { icon: LucideIcon; label: string; onClick: () => void }) { return <button className="icon-button" aria-label={label} title={label} onClick={onClick}><Icon size={17} /></button>; }
export function StateBadge({ task }: { task: Task }) { return <span className={`state-badge state-${task.state}`}><i />{stateNames[task.state]}</span>; }
export function Empty({ icon: Icon, title, children, action, compact = false }: { icon: LucideIcon; title: string; children?: ReactNode; action?: ReactNode; compact?: boolean }) { return <div className={`empty ${compact ? 'compact' : ''}`}><div className="empty-icon"><Icon size={25} strokeWidth={1.4} /></div><h3>{title}</h3>{children && <p>{children}</p>}{action}</div>; }
export function ErrorBox({ message }: { message: string | null }) { return message ? <div className="error-box" role="alert"><AlertCircle size={16} /><span>{message}</span></div> : null; }
export function Loading() { return <div className="loading" role="status"><LoaderCircle size={20} className="spin" /> Carregando…</div>; }
export function Dialog({ title, children, onClose, wide = false }: { title: string; children: ReactNode; onClose: () => void; wide?: boolean }) {
  const ref = useRef<HTMLDialogElement>(null); const titleId=useId();
  useEffect(() => { ref.current?.showModal(); ref.current?.querySelector<HTMLElement>('input:not([type="checkbox"]), textarea, select')?.focus(); }, []);
  return <dialog className={`dialog ${wide ? 'wide' : ''}`} ref={ref} aria-labelledby={titleId} onCancel={onClose} onClick={event => { if (event.target === event.currentTarget) onClose(); }}><header><h2 id={titleId}>{title}</h2><IconButton icon={X} label="Fechar" onClick={onClose} /></header>{children}</dialog>;
}
export function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) { return <label className="field"><span>{label}</span>{children}{hint && <small>{hint}</small>}</label>; }
export function PageHead({ eyebrow, title, children }: { eyebrow?: string; title: string; children?: ReactNode }) { return <div className="page-head"><div>{eyebrow && <p className="eyebrow">{eyebrow}</p>}<h1>{title}</h1></div><div className="head-actions">{children}</div></div>; }
export function TaskRow({ task, onOpen }: { task: Task; onOpen: () => void }) { return <button className="task-row" onClick={onOpen}><span className={`task-symbol state-${task.state}`}>{task.state === 'Done' ? <Check size={15} /> : <i />}</span><span className="grow"><strong>{task.title}</strong><small>{task.id}</small></span><StateBadge task={task} /><span className="mono muted">{usd(task.spent_micros)}</span><ChevronRight size={15} /></button>; }
export function AsyncForm({ submit, children, label = 'Salvar', icon: Icon = Plus, after }: { submit: (form: FormData) => Promise<void>; children: ReactNode; label?: string; icon?: LucideIcon; after?: () => void }) {
  const [busy, setBusy] = useState(false); const [error, setError] = useState<string | null>(null);
  async function onSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault(); const form = new FormData(event.currentTarget); setBusy(true); setError(null);
    try { await submit(form); after?.(); } catch (error) { setError(error instanceof Error ? error.message : String(error)); } finally { setBusy(false); }
  }
  return <form onSubmit={onSubmit} className="form"><fieldset disabled={busy}>{children}</fieldset><ErrorBox message={error} /><footer><Button type="submit" tone="primary" disabled={busy} icon={busy ? LoaderCircle : Icon}>{busy ? 'Aguarde…' : label}</Button></footer></form>;
}
