import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';

import '@fontsource/ibm-plex-sans/400.css';
import '@fontsource/ibm-plex-sans/500.css';
import '@fontsource/ibm-plex-sans/600.css';
import '@fontsource/ibm-plex-mono/400.css';
import '@fontsource/pixelify-sans/700.css';
import './styles/tokens.css';
import './styles/base.css';

import { api } from './api';
import { App } from './App';
import { ContextMenuProvider } from './components/ContextMenu';
import { ErrorBoundary } from './components/ErrorBoundary';

// Errors outside drawing (handlers, promises) go to the log file too.
window.addEventListener('error', (e) => api.reportError({ kind: 'error', message: e.message, ...(e.error instanceof Error && e.error.stack ? { stack: e.error.stack } : {}) }));
window.addEventListener('unhandledrejection', (e) => {
  const reason = e.reason as Error | undefined;
  api.reportError({ kind: 'unhandled rejection', message: String(reason?.message ?? e.reason), ...(reason?.stack ? { stack: reason.stack } : {}) });
});

const root = document.getElementById('root');
if (!root) throw new Error('The page has no #root element');
createRoot(root).render(
  <StrictMode>
    <ErrorBoundary>
      <ContextMenuProvider>
        <App />
      </ContextMenuProvider>
    </ErrorBoundary>
  </StrictMode>,
);
