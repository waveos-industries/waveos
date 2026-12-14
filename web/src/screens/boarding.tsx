import { ArrowRight } from 'lucide-react';
import { useEffect, useState, type FormEvent } from 'react';
import { api } from '../api/api';
import { ErrorBox, Field, WaveMark } from '../components/components';
import { PersonCrest, accents } from '../components/me';
import { Wave } from '../components/wave';
import type { Accent, MeInput } from '../types';

const swell = [0.12, 0.3, 0.55, 0.85, 1, 0.7, 0.45, 0.65, 0.9, 0.6, 0.35, 0.18];

function savedAccent(): Accent {
  const saved = typeof localStorage === 'undefined' ? null : localStorage.getItem('waveos.accent');
  return saved === 'emerald' || saved === 'teal' ? saved : 'orange';
}

export function MeFields({
  value,
  onChange,
  autoFocus = false,
}: {
  value: MeInput;
  onChange: (next: MeInput) => void;
  autoFocus?: boolean;
}) {
  return (
    <>
      <Field label="Nome">
        <input
          name="name"
          value={value.name}
          maxLength={60}
          autoComplete="name"
          required
          autoFocus={autoFocus}
          onChange={event => onChange({ ...value, name: event.target.value })}
        />
      </Field>
      <Field label="E-mail" hint="Opcional. Fica só nesta máquina.">
        <input
          name="email"
          type="email"
          value={value.email}
          maxLength={254}
          autoComplete="email"
          onChange={event => onChange({ ...value, email: event.target.value })}
        />
      </Field>
      <div className="field">
        <span id="me-accent-label">Cor</span>
        <div className="me-accents" role="radiogroup" aria-labelledby="me-accent-label">
          {accents.map(([id, label, color]) => (
            <button
              key={id}
              type="button"
              role="radio"
              className={`accent-swatch ${value.accent === id ? 'active' : ''}`}
              style={{ background: color }}
              title={label}
              aria-checked={value.accent === id}
              aria-label={label}
              onClick={() => onChange({ ...value, accent: id })}
            />
          ))}
        </div>
      </div>
    </>
  );
}

export function Boarding({ save }: { save: (input: MeInput) => Promise<void> }) {
  const [value, setValue] = useState<MeInput>(() => ({
    name: '',
    email: '',
    accent: savedAccent(),
  }));
  const [touched, setTouched] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (touched) return;
    const controller = new AbortController();
    api<{ name: string; email: string }>('me/suggestion', 'GET', undefined, controller.signal).then(
      suggestion =>
        setValue(previous =>
          previous.name || previous.email ? previous : { ...previous, ...suggestion }
        ),
      () => {}
    );
    return () => controller.abort();
  }, [touched]);

  useEffect(() => {
    document.documentElement.dataset.accent = value.accent;
  }, [value.accent]);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (!value.name.trim() || busy) return;
    setBusy(true);
    setError(null);
    try {
      await save(value);
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : 'Não foi possível embarcar');
      setBusy(false);
    }
  }

  return (
    <main className="boarding">
      <form className="boarding-card" onSubmit={submit} aria-labelledby="boarding-title">
        <p className="boarding-brand eyebrow">
          <WaveMark size={14} /> WaveOS · Embarque
        </p>
        <div className="boarding-wave">
          <Wave values={swell} state="InProgress" />
        </div>
        <div className="boarding-crest">
          <PersonCrest me={value} size={72} />
        </div>
        <h1 id="boarding-title">Quem está no comando?</h1>
        <p className="boarding-lead">Seus agentes já são uma tripulação. Falta quem conduz.</p>
        <MeFields
          value={value}
          autoFocus
          onChange={next => {
            setTouched(true);
            setValue(next);
          }}
        />
        <ErrorBox message={error} />
        <button type="submit" className="button primary" disabled={!value.name.trim() || busy}>
          {busy ? 'Embarcando…' : 'Embarcar'}
          <ArrowRight size={15} />
        </button>
        <small className="boarding-note">Tudo fica nesta máquina.</small>
      </form>
    </main>
  );
}
