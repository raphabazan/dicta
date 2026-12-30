import { createServer } from 'vite';
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { test } from 'node:test';
import assert from 'node:assert/strict';

test('history exposes the player only for retained audio and keeps copy available', async () => {
  const server = await createServer({
    configFile: false, server: { middlewareMode: true, hmr: false, watch: null },
    esbuild: { jsx: 'automatic' }, optimizeDeps: { noDiscovery: true },
  });
  globalThis.location = new URL('http://localhost/');
  try {
    const { HistoryView } = await server.ssrLoadModule('/src/LibraryViews.tsx');
    const history = [true, false].map((has_audio, id) => ({
      id, has_audio, timestamp: 1, text: 'teste', duration_ms: 1000,
    }));
    const render = (phase) => renderToStaticMarkup(createElement(HistoryView, {
      app: { session: { phase }, history, pending: new Set() },
    }));
    const html = render('idle');
    assert.equal(html.match(/Ouvir gravação de/g)?.length, 1);
    assert.equal(html.match(/Copiar texto de/g)?.length, 2);
    assert.doesNotMatch(html, /<audio/);
    assert.match(render('recording'), /recording-toggle[^>]*disabled/);
  } finally {
    delete globalThis.location;
    await server.close();
  }
});
