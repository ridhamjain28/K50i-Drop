const state = {
  auth: null,
  hostInfo: null,
  selectedIfaceIdx: 0,
  items: [],
  filter: 'all',
  ws: null,
  hostPanelOpen: true,
};

const els = {
  pairScreen: document.getElementById('pair-screen'),
  pairForm: document.getElementById('pair-form'),
  pinInput: document.getElementById('pin-input'),
  pairError: document.getElementById('pair-error'),
  appShell: document.getElementById('app-shell'),
  mainGrid: document.querySelector('.main-grid'),
  wsDot: document.getElementById('ws-dot'),
  wsStatus: document.getElementById('ws-status'),
  presencePills: document.getElementById('presence-pills'),
  toggleHostBtn: document.getElementById('toggle-host-btn'),
  hostPanel: document.getElementById('host-panel'),
  netTabs: document.getElementById('net-tabs'),
  qrImg: document.getElementById('qr-img'),
  activeUrl: document.getElementById('active-url'),
  copyUrlBtn: document.getElementById('copy-url-btn'),
  hostPin: document.getElementById('host-pin'),
  rotatePinBtn: document.getElementById('rotate-pin-btn'),
  inboxDirInput: document.getElementById('inbox-dir-input'),
  saveInboxBtn: document.getElementById('save-inbox-btn'),
  openInboxBtn: document.getElementById('open-inbox-btn'),
  lockToggleBtn: document.getElementById('lock-toggle-btn'),
  devicesList: document.getElementById('devices-list'),
  dropzone: document.getElementById('dropzone'),
  fileInput: document.getElementById('file-input'),
  folderInput: document.getElementById('folder-input'),
  uploadProgress: document.getElementById('upload-progress'),
  uploadLabel: document.getElementById('upload-label'),
  uploadPct: document.getElementById('upload-pct'),
  uploadBar: document.getElementById('upload-bar'),
  textForm: document.getElementById('text-form'),
  textInput: document.getElementById('text-input'),
  feedList: document.getElementById('feed-list'),
  feedFilters: document.getElementById('feed-filters'),
  itemCount: document.getElementById('item-count'),
  toastContainer: document.getElementById('toast-container'),
};

function showToast(msg) {
  const div = document.createElement('div');
  div.className = 'toast';
  div.textContent = msg;
  els.toastContainer.appendChild(div);
  setTimeout(() => div.remove(), 3000);
}

function formatBytes(bytes) {
  if (!Number.isFinite(bytes) || bytes < 1024) return `${bytes || 0} B`;
  const units = ['KB', 'MB', 'GB'];
  let val = bytes / 1024;
  let i = 0;
  while (val >= 1024 && i < units.length - 1) {
    val /= 1024;
    i += 1;
  }
  return `${val.toFixed(1)} ${units[i]}`;
}

function formatTime(iso) {
  try {
    return new Date(iso).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  } catch {
    return '';
  }
}

async function api(url, options = {}) {
  const res = await fetch(url, {
    credentials: 'same-origin',
    ...options,
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) {
    throw new Error(data.error || `Request failed (${res.status})`);
  }
  return data;
}

async function init() {
  if ('serviceWorker' in navigator) {
    navigator.serviceWorker.register('/sw.js').catch(() => {});
  }

  const params = new URLSearchParams(window.location.search);
  if (params.get('pairError')) {
    els.pairError.textContent = 'Pairing link expired or locked. Enter the current 6-digit PIN.';
    els.pairError.classList.remove('hidden');
  }

  const auth = await api('/api/auth/status');
  state.auth = auth;

  if (!auth.authenticated) {
    els.pairScreen.classList.remove('hidden');
    els.appShell.classList.add('hidden');
    return;
  }

  els.pairScreen.classList.add('hidden');
  els.appShell.classList.remove('hidden');

  if (auth.isHost) {
    els.toggleHostBtn.classList.remove('hidden');
    els.hostPanel.classList.remove('hidden');
    els.mainGrid.classList.add('has-host');
    await loadHostInfo();
  }

  await loadItems();
  connectWebSocket();
}

async function loadHostInfo() {
  const info = await api('/api/host/info');
  state.hostInfo = info;
  els.hostPin.textContent = info.pin;
  els.inboxDirInput.value = info.inboxDir;
  els.lockToggleBtn.textContent = info.locked ? 'Unlock Pairing' : 'Lock Pairing';

  renderNetworkTabs();
  renderDevicesList();
}

function renderNetworkTabs() {
  const ifaces = state.hostInfo?.interfaces || [];
  els.netTabs.innerHTML = '';
  if (ifaces.length === 0) {
    els.activeUrl.textContent = `http://localhost:${state.hostInfo?.port || 3456}`;
    return;
  }
  if (state.selectedIfaceIdx >= ifaces.length) state.selectedIfaceIdx = 0;

  ifaces.forEach((iface, idx) => {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = `net-tab ${idx === state.selectedIfaceIdx ? 'active' : ''}`;
    btn.textContent = `${iface.kind} (${iface.ip})`;
    btn.addEventListener('click', () => {
      state.selectedIfaceIdx = idx;
      renderNetworkTabs();
    });
    els.netTabs.appendChild(btn);
  });

  const active = ifaces[state.selectedIfaceIdx];
  els.qrImg.src = active.qrDataUrl;
  els.activeUrl.textContent = active.url;
}

function renderDevicesList() {
  const devices = state.hostInfo?.devices || [];
  els.devicesList.innerHTML = '';
  if (devices.length === 0) {
    const li = document.createElement('li');
    li.className = 'muted-sm';
    li.textContent = 'No phone paired yet. Scan the QR code with your Redmi K50i.';
    els.devicesList.appendChild(li);
    return;
  }

  for (const dev of devices) {
    const li = document.createElement('li');
    li.className = 'device-item';

    const left = document.createElement('div');
    const nameEl = document.createElement('div');
    nameEl.textContent = dev.name;
    const subEl = document.createElement('div');
    subEl.className = 'muted-sm';
    subEl.textContent = `Paired ${formatTime(dev.pairedAt)}`;
    left.append(nameEl, subEl);

    const revokeBtn = document.createElement('button');
    revokeBtn.type = 'button';
    revokeBtn.className = 'btn btn-sm btn-danger';
    revokeBtn.textContent = 'Revoke';
    revokeBtn.addEventListener('click', async () => {
      await api(`/api/host/devices/${encodeURIComponent(dev.id)}`, { method: 'DELETE' });
      showToast(`Revoked ${dev.name}`);
      await loadHostInfo();
    });

    li.append(left, revokeBtn);
    els.devicesList.appendChild(li);
  }
}

async function loadItems() {
  const data = await api('/api/items');
  state.items = data.items || [];
  renderPresence(data.onlineDevices || []);
  renderFeed();
}

function renderPresence(devices) {
  els.presencePills.innerHTML = '';
  for (const dev of devices) {
    const span = document.createElement('span');
    span.className = 'pill';
    span.textContent = dev.label;
    els.presencePills.appendChild(span);
  }
}

function getFileBadge(item) {
  const mime = (item.mimeType || '').toLowerCase();
  const name = (item.fileName || '').toLowerCase();
  if (mime.startsWith('image/')) return 'IMG';
  if (mime.startsWith('video/')) return 'VID';
  if (mime.startsWith('audio/')) return 'AUD';
  if (name.endsWith('.apk')) return 'APK';
  if (name.endsWith('.pdf')) return 'PDF';
  if (name.endsWith('.zip') || name.endsWith('.rar') || name.endsWith('.7z')) return 'ZIP';
  return 'FILE';
}

function getFilteredItems() {
  if (state.filter === 'all') return state.items;
  if (state.filter === 'text') return state.items.filter((i) => i.kind === 'text');
  if (state.filter === 'media') {
    return state.items.filter(
      (i) => i.kind === 'file' && (i.mimeType?.startsWith('image/') || i.mimeType?.startsWith('video/'))
    );
  }
  return state.items.filter((i) => i.kind === 'file');
}

function renderFeed() {
  const visible = getFilteredItems();
  els.itemCount.textContent = `${visible.length} item${visible.length === 1 ? '' : 's'}`;
  els.feedList.innerHTML = '';

  if (visible.length === 0) {
    const empty = document.createElement('div');
    empty.className = 'empty-state';
    empty.textContent =
      state.items.length === 0
        ? 'Nothing shared yet. Send a file, photo, screenshot, or link above.'
        : 'No items match this filter.';
    els.feedList.appendChild(empty);
    return;
  }

  for (const item of visible) {
    const card = document.createElement('div');
    card.className = 'feed-item';

    const meta = document.createElement('div');
    meta.className = 'feed-meta';
    const sender = document.createElement('span');
    sender.textContent = `${item.sender} • ${formatTime(item.createdAt)}`;
    meta.appendChild(sender);
    card.appendChild(meta);

    if (item.kind === 'text') {
      const body = document.createElement('div');
      body.className = 'feed-text';
      body.textContent = item.text;
      card.appendChild(body);

      const actions = document.createElement('div');
      actions.className = 'feed-actions';

      const copyBtn = document.createElement('button');
      copyBtn.type = 'button';
      copyBtn.className = 'btn btn-sm';
      copyBtn.textContent = 'Copy';
      copyBtn.addEventListener('click', async () => {
        try {
          await navigator.clipboard.writeText(item.text);
          showToast('Copied to clipboard');
        } catch {
          showToast('Clipboard blocked by browser');
        }
      });
      actions.appendChild(copyBtn);

      const pcClipBtn = document.createElement('button');
      pcClipBtn.type = 'button';
      pcClipBtn.className = 'btn btn-sm';
      pcClipBtn.textContent = 'Copy to PC';
      pcClipBtn.addEventListener('click', async () => {
        try {
          await api('/api/pc-clipboard', {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ text: item.text }),
          });
          showToast('Copied to Windows PC clipboard');
        } catch (err) {
          showToast(err.message);
        }
      });
      actions.appendChild(pcClipBtn);

      if (item.isUrl) {
        const openLink = document.createElement('a');
        openLink.className = 'btn btn-sm btn-primary';
        openLink.href = item.text;
        openLink.target = '_blank';
        openLink.rel = 'noopener noreferrer';
        openLink.textContent = 'Open Link';
        actions.appendChild(openLink);
      }

      const delBtn = createDeleteBtn(item.id);
      actions.appendChild(delBtn);
      card.appendChild(actions);
    } else if (item.kind === 'file') {
      const fileRow = document.createElement('div');
      fileRow.className = 'feed-file-row';

      const leftWrap = document.createElement('div');
      leftWrap.className = 'feed-file-left';

      const badge = document.createElement('span');
      badge.className = 'file-badge';
      badge.textContent = getFileBadge(item);

      const nameDiv = document.createElement('div');
      nameDiv.className = 'feed-file-name';
      nameDiv.textContent = item.relativePath || item.fileName;
      leftWrap.append(badge, nameDiv);

      const sizeSpan = document.createElement('span');
      sizeSpan.className = 'muted-sm tabular-nums';
      sizeSpan.textContent = formatBytes(item.size);
      fileRow.append(leftWrap, sizeSpan);
      card.appendChild(fileRow);

      const fileUrl = `/api/files/${encodeURIComponent(item.id)}`;
      if (item.mimeType?.startsWith('image/')) {
        const img = document.createElement('img');
        img.src = fileUrl;
        img.alt = item.fileName;
        img.loading = 'lazy';
        img.className = 'feed-preview-img';
        card.appendChild(img);
      } else if (item.mimeType?.startsWith('video/')) {
        const video = document.createElement('video');
        video.src = fileUrl;
        video.controls = true;
        video.preload = 'metadata';
        video.className = 'feed-preview-video';
        card.appendChild(video);
      }

      const actions = document.createElement('div');
      actions.className = 'feed-actions';

      const dl = document.createElement('a');
      dl.className = 'btn btn-sm btn-primary';
      dl.href = `${fileUrl}?download=1`;
      dl.download = item.fileName;
      dl.textContent = 'Download';
      actions.appendChild(dl);

      actions.appendChild(createDeleteBtn(item.id));
      card.appendChild(actions);
    }

    els.feedList.appendChild(card);
  }
}

function createDeleteBtn(id) {
  const btn = document.createElement('button');
  btn.type = 'button';
  btn.className = 'btn btn-sm btn-ghost';
  btn.textContent = 'Remove';
  btn.addEventListener('click', async () => {
    await api(`/api/items/${encodeURIComponent(id)}`, { method: 'DELETE' });
  });
  return btn;
}

function connectWebSocket() {
  const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
  const ws = new WebSocket(`${proto}//${window.location.host}/ws`);
  state.ws = ws;

  ws.addEventListener('open', () => {
    els.wsDot.className = 'dot dot-online';
    els.wsStatus.textContent = 'Connected';
  });

  ws.addEventListener('close', () => {
    els.wsDot.className = 'dot dot-offline';
    els.wsStatus.textContent = 'Reconnecting…';
    setTimeout(connectWebSocket, 2000);
  });

  ws.addEventListener('message', (event) => {
    let msg;
    try {
      msg = JSON.parse(event.data);
    } catch {
      return;
    }

    if (msg.type === 'presence') {
      renderPresence(msg.payload || []);
    } else if (msg.type === 'item:added') {
      if (!state.items.some((i) => i.id === msg.payload.id)) {
        state.items.unshift(msg.payload);
        renderFeed();
      }
    } else if (msg.type === 'item:deleted') {
      state.items = state.items.filter((i) => i.id !== msg.payload.id);
      renderFeed();
    } else if (msg.type === 'upload:progress') {
      const { fileName, receivedBytes, totalBytes } = msg.payload;
      const pct = totalBytes ? Math.min(99, Math.round((receivedBytes / totalBytes) * 100)) : 0;
      els.uploadProgress.classList.remove('hidden');
      els.uploadLabel.textContent = `Receiving ${fileName} (${formatBytes(receivedBytes)})`;
      els.uploadPct.textContent = `${pct}%`;
      els.uploadBar.style.width = `${pct}%`;
    } else if (msg.type === 'upload:done') {
      els.uploadProgress.classList.add('hidden');
      els.uploadBar.style.width = '0%';
    }
  });
}

function uploadFiles(fileList) {
  const files = Array.from(fileList || []);
  if (files.length === 0) return;

  const form = new FormData();
  for (const file of files) {
    const rel = file.webkitRelativePath || file.name;
    form.append('files', file, rel);
  }

  const xhr = new XMLHttpRequest();
  xhr.open('POST', '/api/upload');
  xhr.withCredentials = true;

  els.uploadProgress.classList.remove('hidden');
  els.uploadLabel.textContent = `Sending ${files.length} file${files.length > 1 ? 's' : ''}…`;
  els.uploadPct.textContent = '0%';
  els.uploadBar.style.width = '0%';

  xhr.upload.addEventListener('progress', (e) => {
    if (!e.lengthComputable) return;
    const pct = Math.round((e.loaded / e.total) * 100);
    els.uploadPct.textContent = `${pct}%`;
    els.uploadBar.style.width = `${pct}%`;
    els.uploadLabel.textContent = `Sending (${formatBytes(e.loaded)} / ${formatBytes(e.total)})`;
  });

  xhr.addEventListener('load', () => {
    els.uploadProgress.classList.add('hidden');
    els.uploadBar.style.width = '0%';
    if (xhr.status >= 200 && xhr.status < 300) {
      showToast(`Sent ${files.length} file${files.length > 1 ? 's' : ''}`);
    } else {
      showToast('Upload failed');
    }
  });

  xhr.addEventListener('error', () => {
    els.uploadProgress.classList.add('hidden');
    showToast('Network error during upload');
  });

  xhr.send(form);
}

// Event Listeners
els.pairForm.addEventListener('submit', async (e) => {
  e.preventDefault();
  els.pairError.classList.add('hidden');
  try {
    await api('/api/pair', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ pin: els.pinInput.value }),
    });
    window.location.reload();
  } catch (err) {
    els.pairError.textContent = err.message;
    els.pairError.classList.remove('hidden');
  }
});

els.toggleHostBtn.addEventListener('click', () => {
  state.hostPanelOpen = !state.hostPanelOpen;
  els.hostPanel.classList.toggle('hidden', !state.hostPanelOpen);
  els.mainGrid.classList.toggle('has-host', state.hostPanelOpen);
});

els.copyUrlBtn.addEventListener('click', async () => {
  const url = els.activeUrl.textContent;
  await navigator.clipboard.writeText(url);
  showToast('URL copied');
});

els.rotatePinBtn.addEventListener('click', async () => {
  await api('/api/host/rotate-pin', { method: 'POST' });
  await loadHostInfo();
  showToast('Generated new PIN & QR link');
});

els.saveInboxBtn.addEventListener('click', async () => {
  try {
    await api('/api/host/inbox-dir', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ inboxDir: els.inboxDirInput.value }),
    });
    showToast('Updated auto-save folder');
  } catch (err) {
    showToast(err.message);
  }
});

els.openInboxBtn.addEventListener('click', async () => {
  await api('/api/host/open-inbox', { method: 'POST' });
});

els.lockToggleBtn.addEventListener('click', async () => {
  const nextLocked = !state.hostInfo?.locked;
  await api('/api/host/lock', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ locked: nextLocked }),
  });
  await loadHostInfo();
  showToast(nextLocked ? 'Pairing locked' : 'Pairing unlocked');
});

els.fileInput.addEventListener('change', (e) => {
  uploadFiles(e.target.files);
  e.target.value = '';
});

els.folderInput.addEventListener('change', (e) => {
  uploadFiles(e.target.files);
  e.target.value = '';
});

els.dropzone.addEventListener('dragover', (e) => {
  e.preventDefault();
  els.dropzone.classList.add('dragover');
});

els.dropzone.addEventListener('dragleave', () => {
  els.dropzone.classList.remove('dragover');
});

els.dropzone.addEventListener('drop', (e) => {
  e.preventDefault();
  els.dropzone.classList.remove('dragover');
  if (e.dataTransfer?.files?.length) {
    uploadFiles(e.dataTransfer.files);
  }
});

els.textForm.addEventListener('submit', async (e) => {
  e.preventDefault();
  const text = els.textInput.value.trim();
  if (!text) return;
  try {
    await api('/api/text', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ text }),
    });
    els.textInput.value = '';
  } catch (err) {
    showToast(err.message);
  }
});

els.textInput.addEventListener('keydown', (e) => {
  if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
    e.preventDefault();
    els.textForm.requestSubmit();
  }
});

els.feedFilters.addEventListener('click', (e) => {
  const btn = e.target.closest('.filter-chip');
  if (!btn) return;
  state.filter = btn.dataset.filter || 'all';
  els.feedFilters.querySelectorAll('.filter-chip').forEach((el) => {
    el.classList.toggle('active', el === btn);
  });
  renderFeed();
});

window.addEventListener('paste', (e) => {
  if (!state.auth?.authenticated) return;
  const files = Array.from(e.clipboardData?.files || []);
  if (files.length > 0) {
    e.preventDefault();
    uploadFiles(files);
  }
});

init().catch((err) => {
  console.error(err);
  showToast('Failed to initialize app');
});
