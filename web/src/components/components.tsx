import { useEffect, useId, useRef, useState, type FormEvent, type ReactNode } from 'react';
import {
  AlertCircle,
  CheckCircle2,
  Info,
  LoaderCircle,
  Plus,
  ShieldAlert,
  X,
  type LucideIcon,
} from 'lucide-react';
import { stateNames } from '../utils/model';
import type { Priority, Task } from '../types';

const priorityLabels: Record<Priority, string> = {
  low: 'Baixa',
  medium: 'Média',
  high: 'Alta',
  urgent: 'Urgente',
};

export function WaveMark({ size }: { size: number }) {
  return (
    <svg width={size} height={size} viewBox="3 2.5 26 26" aria-hidden="true">
      <path
        d="m6 12 5 10 5-13 5 13 5-10"
        fill="none"
        stroke="currentColor"
        strokeWidth="3"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );
}

export function PriorityBadge({ priority }: { priority?: Priority }) {
  if (!priority || priority === 'medium') return null;
  return <span className={`priority-badge priority-${priority}`}>{priorityLabels[priority]}</span>;
}

export type ToastTone = 'neutral' | 'success' | 'attention' | 'error';

interface ToastItem {
  id: number;
  message: string;
  tone: ToastTone;
}

type ToastListener = (items: ToastItem[]) => void;

let toastSeq = 1;
let toastItems: ToastItem[] = [];
const toastListeners = new Set<ToastListener>();

function emitToasts() {
  for (const listener of toastListeners) {
    listener(toastItems);
  }
}

export function dismissToast(id: number) {
  toastItems = toastItems.filter(item => item.id !== id);
  emitToasts();
}

export function toast(message: string, tone: ToastTone = 'neutral', durationMs = 3600) {
  const id = toastSeq++;
  toastItems = [...toastItems.slice(-4), { id, message, tone }];
  emitToasts();
  if (durationMs > 0) {
    setTimeout(() => dismissToast(id), durationMs);
  }
  return id;
}

export function ToastHost() {
  const [items, setItems] = useState<ToastItem[]>(toastItems);

  useEffect(() => {
    toastListeners.add(setItems);
    return () => {
      toastListeners.delete(setItems);
    };
  }, []);

  if (!items.length) return null;

  return (
    <div className="toast-host" role="region" aria-label="Notificações">
      {items.map(item => {
        const Icon =
          item.tone === 'success'
            ? CheckCircle2
            : item.tone === 'error'
              ? AlertCircle
              : item.tone === 'attention'
                ? ShieldAlert
                : Info;
        return (
          <div key={item.id} className={`toast toast-${item.tone}`} role="status">
            <Icon size={15} />
            <span>{item.message}</span>
            <button
              className="toast-close"
              aria-label="Fechar notificação"
              onClick={() => dismissToast(item.id)}
            >
              <X size={13} />
            </button>
          </div>
        );
      })}
    </div>
  );
}

export function Button({
  children,
  onClick,
  tone = '',
  disabled,
  type = 'button',
  icon: Icon,
  title,
}: {
  children?: ReactNode;
  onClick?: () => void;
  tone?: string;
  disabled?: boolean;
  type?: 'button' | 'submit';
  icon?: LucideIcon;
  title?: string;
}) {
  return (
    <button
      type={type}
      className={`button ${tone}`}
      onClick={onClick}
      disabled={disabled}
      title={title}
      aria-label={title}
    >
      {Icon && <Icon size={15} />}
      {children}
    </button>
  );
}

export function IconButton({
  icon: Icon,
  label,
  onClick,
}: {
  icon: LucideIcon;
  label: string;
  onClick: () => void;
}) {
  return (
    <button className="icon-button" aria-label={label} title={label} onClick={onClick}>
      <Icon size={17} />
    </button>
  );
}

export function StateBadge({ task }: { task: Task }) {
  return (
    <span className={`state-badge state-${task.state}`}>
      <i />
      {stateNames[task.state]}
    </span>
  );
}

export function Empty({
  icon: Icon,
  title,
  children,
  action,
  compact = false,
}: {
  icon: LucideIcon;
  title: string;
  children?: ReactNode;
  action?: ReactNode;
  compact?: boolean;
}) {
  return (
    <div className={`empty ${compact ? 'compact' : ''}`}>
      <div className="empty-icon">
        <Icon size={25} strokeWidth={1.4} />
      </div>
      <h3>{title}</h3>
      {children && <p>{children}</p>}
      {action}
    </div>
  );
}

export function ErrorBox({ message }: { message: string | null }) {
  return message ? (
    <div className="error-box" role="alert">
      <AlertCircle size={16} />
      <span>{message}</span>
    </div>
  ) : null;
}

export function Loading() {
  return (
    <div className="loading" role="status">
      <LoaderCircle size={20} className="spin" /> Carregando…
    </div>
  );
}

export function Dialog({
  title,
  children,
  onClose,
  wide = false,
}: {
  title: string;
  children: ReactNode;
  onClose: () => void;
  wide?: boolean;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();

  useEffect(() => {
    ref.current?.showModal();
    ref.current
      ?.querySelector<HTMLElement>('input:not([type="checkbox"]), textarea, select')
      ?.focus();
  }, []);

  return (
    <dialog
      className={`dialog ${wide ? 'wide' : ''}`}
      ref={ref}
      aria-labelledby={titleId}
      onCancel={onClose}
      onClick={event => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <header>
        <h2 id={titleId}>{title}</h2>
        <IconButton icon={X} label="Fechar" onClick={onClose} />
      </header>
      {children}
    </dialog>
  );
}

export function ConfirmDialog({
  title,
  message,
  confirmLabel = 'Confirmar',
  tone = 'danger',
  onConfirm,
  onClose,
}: {
  title: string;
  message: string;
  confirmLabel?: string;
  tone?: string;
  onConfirm: () => void | Promise<void>;
  onClose: () => void;
}) {
  const [busy, setBusy] = useState(false);

  async function handleConfirm() {
    setBusy(true);
    try {
      await onConfirm();
      onClose();
    } finally {
      setBusy(false);
    }
  }

  return (
    <Dialog title={title} onClose={onClose}>
      <div className="dialog-intro">
        <p>{message}</p>
      </div>
      <div className="confirm-footer">
        <Button onClick={onClose} disabled={busy}>
          Cancelar
        </Button>
        <Button tone={tone} disabled={busy} onClick={() => void handleConfirm()}>
          {busy ? 'Aguarde…' : confirmLabel}
        </Button>
      </div>
    </Dialog>
  );
}

export function Field({
  label,
  hint,
  children,
}: {
  label: string;
  hint?: string;
  children: ReactNode;
}) {
  return (
    <label className="field">
      <span>{label}</span>
      {children}
      {hint && <small>{hint}</small>}
    </label>
  );
}

export function PageHead({
  eyebrow,
  title,
  children,
}: {
  eyebrow?: string;
  title: string;
  children?: ReactNode;
}) {
  return (
    <div className="page-head">
      <div className="page-title">
        <h1>{title}</h1>
        {eyebrow && <p className="eyebrow">{eyebrow}</p>}
      </div>
      <div className="head-actions">{children}</div>
    </div>
  );
}

export function SectionHead({
  title,
  count,
  children,
}: {
  title: string;
  count?: number;
  children?: ReactNode;
}) {
  return (
    <div className="section-head">
      <h2>{title}</h2>
      {count !== undefined && <span>{count}</span>}
      {children && <div className="section-action">{children}</div>}
    </div>
  );
}

export function LineItem({
  icon: Icon,
  title,
  detail,
  children,
}: {
  icon: LucideIcon;
  title: ReactNode;
  detail?: ReactNode;
  children?: ReactNode;
}) {
  return (
    <div className="line-item">
      <Icon size={16} />
      <div className="grow">
        <strong>{title}</strong>
        {detail && <p>{detail}</p>}
      </div>
      {children && <div className="inline-actions">{children}</div>}
    </div>
  );
}

export function AsyncForm({
  submit,
  children,
  label = 'Salvar',
  icon: Icon = Plus,
  after,
  cancel,
  tone = 'primary',
}: {
  submit: (form: FormData) => Promise<void>;
  children: ReactNode;
  label?: string;
  icon?: LucideIcon;
  after?: () => void;
  cancel?: () => void;
  tone?: string;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function onSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    setBusy(true);
    setError(null);
    try {
      await submit(form);
      after?.();
    } catch (error) {
      setError(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  }

  return (
    <form
      onSubmit={onSubmit}
      onKeyDown={event => {
        if (event.key === 'Enter' && (event.metaKey || event.ctrlKey)) {
          event.preventDefault();
          if (!busy) event.currentTarget.requestSubmit();
        }
      }}
      className="form"
    >
      <fieldset disabled={busy}>{children}</fieldset>
      <ErrorBox message={error} />
      <footer>
        {cancel && <Button onClick={cancel}>Cancelar</Button>}
        <Button type="submit" tone={tone} disabled={busy} icon={busy ? LoaderCircle : Icon}>
          {busy ? 'Aguarde…' : label}
        </Button>
      </footer>
    </form>
  );
}
