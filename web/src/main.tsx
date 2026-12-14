import { Component, StrictMode, type ErrorInfo, type ReactNode } from 'react';
import { createRoot } from 'react-dom/client';
import { App } from './app';
import { MeProvider, storedAccent, useMeState } from './components/me';
import { Boarding } from './screens/boarding';
import './styles.css';

class ErrorBoundary extends Component<{ children: ReactNode }, { error: string | null }> {
  state: { error: string | null } = { error: null };
  static getDerivedStateFromError(error: Error) {
    return { error: error.message };
  }
  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error('WaveOS interface', error, info.componentStack);
  }
  render() {
    return this.state.error ? (
      <div className="startup">
        <h1>Não foi possível abrir este painel</h1>
        <p>{this.state.error}</p>
        <button
          className="button primary"
          onClick={() => {
            localStorage.removeItem('waveos.layout');
            location.reload();
          }}
        >
          Reabrir WaveOS
        </button>
      </div>
    ) : (
      this.props.children
    );
  }
}
function Root() {
  const { me, save } = useMeState();
  return me ? <App /> : <Boarding save={save} />;
}

document.documentElement.dataset.accent = storedAccent();
const root = document.getElementById('root');
if (!root) throw new Error('Elemento raiz ausente');
createRoot(root).render(
  <StrictMode>
    <ErrorBoundary>
      <MeProvider>
        <Root />
      </MeProvider>
    </ErrorBoundary>
  </StrictMode>
);
