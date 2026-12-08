import { Component, type ReactNode } from 'react';

import { api } from '../api';
import './ErrorBoundary.css';

interface State {
  error: Error | null;
  logFile: string | null;
}

/**
 * Catches an error while the interface draws, which would otherwise leave an
 * empty window: it says what happened, logs it, and offers to start the
 * interface again. Staged edits live on disk, so they survive the restart.
 */
export class ErrorBoundary extends Component<{ children: ReactNode }, State> {
  override state: State = { error: null, logFile: null };

  static getDerivedStateFromError(error: Error): Partial<State> {
    return { error };
  }

  override componentDidCatch(error: Error, info: { componentStack?: string | null }): void {
    api.reportError({ kind: 'render error', message: error.message, stack: `${error.stack ?? ''}\n${info.componentStack ?? ''}` });
    void api.logFile().then((logFile) => this.setState({ logFile }), () => {});
  }

  override render(): ReactNode {
    const { error, logFile } = this.state;
    if (!error) return this.props.children;
    const details = `${error.message}\n\n${error.stack ?? ''}`;
    return (
      <div className="crash" role="alert">
        <h1>Cubit ran into a problem</h1>
        <p>The interface stopped because of an error. Staged edits are kept on disk and come back when it starts again.</p>
        <pre className="crash-details selectable">{error.message}</pre>
        {logFile && <p className="crash-log selectable">The details are in {logFile}</p>}
        <div className="crash-actions">
          <button className="button primary" onClick={() => location.reload()}>
            Start the interface again
          </button>
          <button className="button" onClick={() => void api.copyText(details)}>
            Copy details
          </button>
        </div>
      </div>
    );
  }
}
