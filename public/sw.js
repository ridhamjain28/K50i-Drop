self.addEventListener('install', () => {
  self.skipWaiting();
});

self.addEventListener('activate', (event) => {
  event.waitUntil(self.clients.claim());
});

self.addEventListener('fetch', (event) => {
  const url = new URL(event.request.url);

  if (event.request.method === 'POST' && url.pathname === '/share-target') {
    event.respondWith(
      (async () => {
        try {
          const formData = await event.request.formData();
          const files = formData.getAll('files').filter((f) => f && f.size > 0);
          const textParts = [
            formData.get('title'),
            formData.get('text'),
            formData.get('url'),
          ]
            .map((v) => (typeof v === 'string' ? v.trim() : ''))
            .filter(Boolean);

          if (files.length > 0) {
            const uploadForm = new FormData();
            for (const f of files) {
              uploadForm.append('files', f, f.name || 'shared-file');
            }
            await fetch('/api/upload', {
              method: 'POST',
              body: uploadForm,
              credentials: 'same-origin',
            });
          } else if (textParts.length > 0) {
            await fetch('/api/text', {
              method: 'POST',
              headers: { 'Content-Type': 'application/json' },
              body: JSON.stringify({ text: textParts.join('\n') }),
              credentials: 'same-origin',
            });
          }
        } catch {
          // Ignore and redirect back to app
        }
        return Response.redirect('/', 303);
      })()
    );
    return;
  }

  event.respondWith(fetch(event.request));
});
