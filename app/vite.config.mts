import { defineConfig, type Plugin } from 'vite';
import react from '@vitejs/plugin-react';

/**
 * The production page is loaded from a file, where response headers do not
 * apply, so its Content Security Policy is written into the HTML. Development
 * needs inline scripts for hot reload and runs without it.
 */
function contentSecurityPolicy(): Plugin {
  const policy = [
    "default-src 'self'",
    "script-src 'self'",
    "style-src 'self' 'unsafe-inline'",
    // blob: for the block icons the page draws itself (view/icons.ts).
    "img-src 'self' data: blob:",
    "font-src 'self'",
    "connect-src 'none'",
    "object-src 'none'",
    "base-uri 'none'",
    "form-action 'none'",
  ].join('; ');
  return {
    name: 'cubit-csp',
    apply: 'build',
    transformIndexHtml: (html) =>
      html.replace('<head>', `<head>\n    <meta http-equiv="Content-Security-Policy" content="${policy}">`),
  };
}

export default defineConfig({
  base: './',
  plugins: [react(), contentSecurityPolicy()],
  // Nothing is inlined as a data: URL: the policy allows fonts only from the app itself.
  build: { outDir: 'dist', emptyOutDir: true, target: 'chrome140', assetsInlineLimit: 0 },
  server: { port: 5199, strictPort: true },
});
