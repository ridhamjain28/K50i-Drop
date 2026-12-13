const http = require('http');
const path = require('path');
const fs = require('fs');
const os = require('os');
const crypto = require('crypto');
const { spawn } = require('child_process');
const express = require('express');
const Busboy = require('busboy');
const QRCode = require('qrcode');
const { WebSocketServer } = require('ws');

const DEFAULT_PORT = Number(process.env.PORT) || 3456;
const DATA_DIR = process.env.K50I_DATA_DIR || __dirname;
const CONFIG_PATH = path.join(DATA_DIR, '.k50i-config.json');
const HISTORY_PATH = path.join(DATA_DIR, '.k50i-history.json');
const DEFAULT_INBOX_DIR =
  process.env.K50I_INBOX_DIR || path.join(os.homedir(), 'Downloads', 'K50i-Drop');
const MAX_HISTORY_ITEMS = 120;

function ensureDir(dirPath) {
  fs.mkdirSync(dirPath, { recursive: true });
}

function generatePin() {
  return String(crypto.randomInt(100000, 999999));
}

function generateToken(bytes = 24) {
  return crypto.randomBytes(bytes).toString('hex');
}

function loadConfig() {
  ensureDir(DATA_DIR);
  let cfg = null;
  if (fs.existsSync(CONFIG_PATH)) {
    try {
      cfg = JSON.parse(fs.readFileSync(CONFIG_PATH, 'utf8'));
    } catch {
      cfg = null;
    }
  }
  if (!cfg || typeof cfg !== 'object') {
    cfg = {
      pin: generatePin(),
      pairToken: generateToken(16),
      inboxDir: DEFAULT_INBOX_DIR,
      locked: false,
      devices: {},
    };
    saveConfig(cfg);
  }
  if (!cfg.pin) cfg.pin = generatePin();
  if (!cfg.pairToken) cfg.pairToken = generateToken(16);
  if (!cfg.inboxDir) cfg.inboxDir = DEFAULT_INBOX_DIR;
  if (typeof cfg.locked !== 'boolean') cfg.locked = false;
  if (!cfg.devices || typeof cfg.devices !== 'object') cfg.devices = {};
  ensureDir(cfg.inboxDir);
  return cfg;
}

function saveConfig(cfg) {
  ensureDir(DATA_DIR);
  fs.writeFileSync(CONFIG_PATH, JSON.stringify(cfg, null, 2), 'utf8');
}

function loadHistory() {
  if (!fs.existsSync(HISTORY_PATH)) return [];
  try {
    const data = JSON.parse(fs.readFileSync(HISTORY_PATH, 'utf8'));
    return Array.isArray(data) ? data : [];
  } catch {
    return [];
  }
}

function saveHistory(items) {
  ensureDir(DATA_DIR);
  fs.writeFileSync(
    HISTORY_PATH,
    JSON.stringify(items.slice(0, MAX_HISTORY_ITEMS), null, 2),
    'utf8'
  );
}

function parseCookies(cookieHeader) {
  const out = {};
  if (!cookieHeader) return out;
  for (const part of cookieHeader.split(';')) {
    const idx = part.indexOf('=');
    if (idx === -1) continue;
    const key = part.slice(0, idx).trim();
    const val = part.slice(idx + 1).trim();
    if (key) out[key] = decodeURIComponent(val);
  }
  return out;
}

function isLocalhostAddress(remoteAddress) {
  if (!remoteAddress) return false;
  return (
    remoteAddress === '127.0.0.1' ||
    remoteAddress === '::1' ||
    remoteAddress === '::ffff:127.0.0.1'
  );
}

function detectDeviceLabel(userAgent = '', explicitName = '') {
  if (explicitName && explicitName.trim()) return explicitName.trim().slice(0, 48);
  const ua = userAgent.toLowerCase();
  if (ua.includes('22041216i') || ua.includes('redmi') || ua.includes('k50i')) {
    return 'Redmi K50i';
  }
  if (ua.includes('android')) return 'Android Phone';
  if (ua.includes('iphone') || ua.includes('ipad')) return 'iOS Device';
  if (ua.includes('windows')) return 'Windows PC';
  if (ua.includes('macintosh')) return 'Mac';
  return 'Paired Device';
}

function sanitizeRelativePath(relPath, fallbackName) {
  const raw = (relPath || fallbackName || 'file').replace(/\\/g, '/');
  const segments = raw
    .split('/')
    .map((s) => s.trim())
    .filter((s) => s && s !== '.' && s !== '..')
    .map((s) => s.replace(/[<>:"|?*\x00-\x1f]/g, '_'));
  if (segments.length === 0) return ['file'];
  return segments;
}

function getUniqueFilePath(baseDir, segments) {
  const dirSegments = segments.slice(0, -1);
  const filename = segments[segments.length - 1];
  const targetDir = path.resolve(baseDir, ...dirSegments);
  const resolvedBase = path.resolve(baseDir);

  if (
    targetDir !== resolvedBase &&
    !targetDir.startsWith(resolvedBase + path.sep)
  ) {
    throw new Error('Invalid destination path');
  }
  ensureDir(targetDir);

  const ext = path.extname(filename);
  const stem = ext ? filename.slice(0, -ext.length) : filename;
  let candidate = path.join(targetDir, filename);
  let counter = 1;
  while (fs.existsSync(candidate)) {
    candidate = path.join(targetDir, `${stem} (${counter})${ext}`);
    counter += 1;
  }
  return {
    fullPath: candidate,
    relativePath: path.relative(resolvedBase, candidate).replace(/\\/g, '/'),
    fileName: path.basename(candidate),
  };
}

function isTailscaleIp(ip) {
  const parts = ip.split('.').map(Number);
  if (parts.length !== 4) return false;
  return parts[0] === 100 && parts[1] >= 64 && parts[1] <= 127;
}

function getNetworkInterfaces(port) {
  const nets = os.networkInterfaces();
  const list = [];
  for (const [name, addrs] of Object.entries(nets)) {
    if (!addrs) continue;
    for (const addr of addrs) {
      if (addr.family !== 'IPv4' || addr.internal) continue;
      if (addr.address.startsWith('169.254.')) continue; // link-local
      let kind = 'LAN / Wi-Fi';
      let priority = 2;
      const lower = name.toLowerCase();
      if (isTailscaleIp(addr.address) || lower.includes('tailscale')) {
        kind = 'Tailscale (Works anywhere)';
        priority = 1;
      } else if (lower.includes('wi-fi') || lower.includes('wifi') || lower.includes('wlan')) {
        kind = 'Wi-Fi';
        priority = 0;
      } else if (lower.includes('local area connection') || lower.includes('hotspot')) {
        kind = 'Hotspot / Direct';
        priority = 1;
      } else if (lower.includes('vethernet') || lower.includes('wsl') || lower.includes('virtual')) {
        kind = 'Virtual Adapter';
        priority = 4;
      }
      list.push({
        name,
        ip: addr.address,
        kind,
        priority,
        url: `http://${addr.address}:${port}`,
      });
    }
  }
  list.sort((a, b) => a.priority - b.priority || a.name.localeCompare(b.name));
  return list;
}

function copyTextToWindowsClipboard(text) {
  return new Promise((resolve, reject) => {
    if (process.platform !== 'win32') {
      return reject(new Error('Host clipboard copy is only supported on Windows'));
    }
    const ps = spawn(
      'powershell',
      [
        '-NoProfile',
        '-Command',
        '[Console]::InputEncoding = [System.Text.Encoding]::UTF8; Set-Clipboard -Value ([Console]::In.ReadToEnd())',
      ],
      { windowsHide: true }
    );
    let err = '';
    ps.stderr.on('data', (d) => (err += d.toString()));
    ps.on('error', reject);
    ps.on('close', (code) => {
      if (code === 0) resolve();
      else reject(new Error(err || `Clipboard exited with ${code}`));
    });
    ps.stdin.write(text, 'utf8');
    ps.stdin.end();
  });
}

function startServer(port = DEFAULT_PORT) {
  let config = loadConfig();
  let history = loadHistory();

  const app = express();
  app.use(express.json({ limit: '2mb' }));

  const server = http.createServer(app);
  const wss = new WebSocketServer({ server, path: '/ws' });
  const clients = new Map(); // ws -> { id, label, isHost }

  function broadcast(type, payload) {
    const msg = JSON.stringify({ type, payload });
    for (const ws of wss.clients) {
      if (ws.readyState === 1) {
        ws.send(msg);
      }
    }
  }

  function getPresence() {
    const seen = new Map();
    for (const info of clients.values()) {
      seen.set(info.id, {
        id: info.id,
        label: info.label,
        isHost: info.isHost,
      });
    }
    return Array.from(seen.values());
  }

  function getAuthContext(req) {
    const isHost = isLocalhostAddress(req.socket?.remoteAddress);
    const cookies = parseCookies(req.headers.cookie);
    const token = cookies.k50i_device || req.headers['x-device-token'];
    const device = token && config.devices[token] ? config.devices[token] : null;
    if (device) {
      device.lastSeen = new Date().toISOString();
    }
    return {
      authenticated: isHost || Boolean(device),
      isHost,
      device,
      token,
    };
  }

  function requireAuth(req, res, next) {
    const auth = getAuthContext(req);
    if (!auth.authenticated) {
      return res.status(401).json({ error: 'Device not paired' });
    }
    req.auth = auth;
    next();
  }

  function requireHost(req, res, next) {
    const auth = getAuthContext(req);
    if (!auth.isHost) {
      return res.status(403).json({ error: 'Host-only action' });
    }
    req.auth = auth;
    next();
  }

  // Public health & auth status
  app.get('/api/health', (_req, res) => {
    res.json({ ok: true, app: 'k50i-drop' });
  });

  app.get('/api/auth/status', (req, res) => {
    const auth = getAuthContext(req);
    res.json({
      authenticated: auth.authenticated,
      isHost: auth.isHost,
      locked: config.locked,
      device: auth.device
        ? { id: auth.device.id, name: auth.device.name }
        : auth.isHost
          ? { id: 'host', name: 'Windows PC (Host)' }
          : null,
    });
  });

  // Pair via PIN or QR token
  app.post('/api/pair', (req, res) => {
    const { pin, pairToken, deviceName } = req.body || {};
    if (config.locked) {
      return res.status(403).json({
        error: 'Pairing is currently locked from the PC host. Unlock it on your PC to pair.',
      });
    }

    const pinMatch = typeof pin === 'string' && pin.trim() === config.pin;
    const tokenMatch =
      typeof pairToken === 'string' && pairToken.trim() === config.pairToken;

    if (!pinMatch && !tokenMatch) {
      return res.status(401).json({ error: 'Invalid PIN or pairing link' });
    }

    const newToken = generateToken(24);
    const id = generateToken(6);
    const name = detectDeviceLabel(req.headers['user-agent'], deviceName);
    config.devices[newToken] = {
      id,
      name,
      userAgent: req.headers['user-agent'] || '',
      pairedAt: new Date().toISOString(),
      lastSeen: new Date().toISOString(),
    };
    saveConfig(config);

    res.setHeader(
      'Set-Cookie',
      `k50i_device=${encodeURIComponent(newToken)}; Path=/; HttpOnly; SameSite=Lax; Max-Age=31536000`
    );
    res.json({
      ok: true,
      device: { id, name },
      token: newToken,
    });
  });

  // Auto-pair route when scanning QR code
  app.get('/pair', (req, res) => {
    const token = typeof req.query.t === 'string' ? req.query.t : '';
    if (!config.locked && token && token === config.pairToken) {
      const newToken = generateToken(24);
      const id = generateToken(6);
      const name = detectDeviceLabel(req.headers['user-agent']);
      config.devices[newToken] = {
        id,
        name,
        userAgent: req.headers['user-agent'] || '',
        pairedAt: new Date().toISOString(),
        lastSeen: new Date().toISOString(),
      };
      saveConfig(config);
      res.setHeader(
        'Set-Cookie',
        `k50i_device=${encodeURIComponent(newToken)}; Path=/; HttpOnly; SameSite=Lax; Max-Age=31536000`
      );
      return res.redirect('/');
    }
    res.redirect('/?pairError=1');
  });

  // Host-only endpoints (PC dashboard)
  app.get('/api/host/info', requireHost, async (req, res) => {
    const actualPort = server.address()?.port || port;
    const interfaces = getNetworkInterfaces(actualPort);
    const withQr = await Promise.all(
      interfaces.map(async (iface) => {
        const pairUrl = `${iface.url}/pair?t=${config.pairToken}`;
        const qrDataUrl = await QRCode.toDataURL(pairUrl, {
          width: 240,
          margin: 1,
          color: { dark: '#0b0f17', light: '#ffffff' },
        });
        return { ...iface, pairUrl, qrDataUrl };
      })
    );

    res.json({
      pin: config.pin,
      locked: config.locked,
      inboxDir: config.inboxDir,
      port: actualPort,
      interfaces: withQr,
      devices: Object.values(config.devices).map((d) => ({
        id: d.id,
        name: d.name,
        pairedAt: d.pairedAt,
        lastSeen: d.lastSeen,
      })),
    });
  });

  app.post('/api/host/lock', requireHost, (req, res) => {
    config.locked = Boolean(req.body?.locked);
    saveConfig(config);
    res.json({ locked: config.locked });
  });

  app.post('/api/host/rotate-pin', requireHost, (_req, res) => {
    config.pin = generatePin();
    config.pairToken = generateToken(16);
    saveConfig(config);
    res.json({ pin: config.pin });
  });

  app.delete('/api/host/devices/:id', requireHost, (req, res) => {
    const targetId = req.params.id;
    for (const [tok, dev] of Object.entries(config.devices)) {
      if (dev.id === targetId) {
        delete config.devices[tok];
      }
    }
    saveConfig(config);
    res.json({ ok: true });
  });

  app.post('/api/host/inbox-dir', requireHost, (req, res) => {
    const nextDir = String(req.body?.inboxDir || '').trim();
    if (!nextDir) return res.status(400).json({ error: 'inboxDir is required' });
    try {
      ensureDir(nextDir);
      config.inboxDir = path.resolve(nextDir);
      saveConfig(config);
      res.json({ inboxDir: config.inboxDir });
    } catch (err) {
      res.status(400).json({ error: `Cannot use folder: ${err.message}` });
    }
  });

  app.post('/api/host/open-inbox', requireHost, (_req, res) => {
    ensureDir(config.inboxDir);
    if (process.platform === 'win32') {
      spawn('explorer.exe', [config.inboxDir], { detached: true, stdio: 'ignore' }).unref();
    }
    res.json({ ok: true, inboxDir: config.inboxDir });
  });

  // Shared authenticated endpoints
  app.get('/api/items', requireAuth, (_req, res) => {
    res.json({
      items: history,
      inboxDir: config.inboxDir,
      onlineDevices: getPresence(),
    });
  });

  app.post('/api/text', requireAuth, (req, res) => {
    const text = String(req.body?.text || '').trim();
    if (!text) return res.status(400).json({ error: 'Text cannot be empty' });

    const senderName = req.auth.isHost
      ? 'Windows PC'
      : req.auth.device?.name || 'Redmi K50i';
    const isUrl = /^https?:\/\/\S+$/i.test(text);

    const item = {
      id: generateToken(8),
      kind: 'text',
      text,
      isUrl,
      sender: senderName,
      createdAt: new Date().toISOString(),
    };
    history.unshift(item);
    history = history.slice(0, MAX_HISTORY_ITEMS);
    saveHistory(history);
    broadcast('item:added', item);

    res.status(201).json({ item });
  });

  app.post('/api/pc-clipboard', requireAuth, async (req, res) => {
    const text = String(req.body?.text || '');
    if (!text) return res.status(400).json({ error: 'Text cannot be empty' });
    try {
      await copyTextToWindowsClipboard(text);
      res.json({ ok: true });
    } catch (err) {
      res.status(500).json({ error: err.message });
    }
  });

  // Streaming multipart upload directly to inboxDir
  app.post('/api/upload', requireAuth, (req, res) => {
    const senderName = req.auth.isHost
      ? 'Windows PC'
      : req.auth.device?.name || 'Redmi K50i';
    const uploadId = req.headers['x-upload-id'] || generateToken(6);
    const totalBytesHeader = Number(req.headers['content-length'] || 0);

    let busboy;
    try {
      busboy = Busboy({ headers: req.headers, preservePath: true });
    } catch (err) {
      return res.status(400).json({ error: `Invalid upload request: ${err.message}` });
    }

    const savedItems = [];
    const writePromises = [];
    let receivedBytes = 0;
    let lastProgressAt = 0;
    let aborted = false;

    busboy.on('file', (_fieldname, fileStream, info) => {
      const { filename, mimeType } = info;
      const segments = sanitizeRelativePath(filename, 'unnamed');
      let dest;
      try {
        dest = getUniqueFilePath(config.inboxDir, segments);
      } catch (err) {
        fileStream.resume();
        aborted = true;
        return;
      }

      const out = fs.createWriteStream(dest.fullPath);
      let fileBytes = 0;

      fileStream.on('data', (chunk) => {
        fileBytes += chunk.length;
        receivedBytes += chunk.length;
        const now = Date.now();
        if (now - lastProgressAt > 150) {
          lastProgressAt = now;
          broadcast('upload:progress', {
            uploadId,
            fileName: dest.fileName,
            receivedBytes,
            totalBytes: totalBytesHeader || receivedBytes,
            sender: senderName,
          });
        }
      });

      const p = new Promise((resolve, reject) => {
        out.on('finish', () => {
          const item = {
            id: generateToken(8),
            kind: 'file',
            fileName: dest.fileName,
            relativePath: dest.relativePath,
            mimeType: mimeType || 'application/octet-stream',
            size: fileBytes,
            sender: senderName,
            createdAt: new Date().toISOString(),
          };
          savedItems.push(item);
          resolve();
        });
        out.on('error', reject);
        fileStream.on('error', reject);
      });

      writePromises.push(p);
      fileStream.pipe(out);
    });

    busboy.on('finish', async () => {
      try {
        await Promise.all(writePromises);
        if (aborted || savedItems.length === 0) {
          return res.status(400).json({ error: 'No valid files uploaded' });
        }
        for (const item of savedItems) {
          history.unshift(item);
          broadcast('item:added', item);
        }
        history = history.slice(0, MAX_HISTORY_ITEMS);
        saveHistory(history);
        broadcast('upload:done', { uploadId, count: savedItems.length });
        res.status(201).json({ items: savedItems });
      } catch (err) {
        res.status(500).json({ error: err.message });
      }
    });

    busboy.on('error', (err) => {
      res.status(500).json({ error: err.message });
    });

    req.pipe(busboy);
  });

  app.get('/api/files/:id', requireAuth, (req, res) => {
    const item = history.find((i) => i.id === req.params.id && i.kind === 'file');
    if (!item) return res.status(404).json({ error: 'File not found' });

    const fullPath = path.resolve(config.inboxDir, item.relativePath);
    const resolvedBase = path.resolve(config.inboxDir);
    if (!fullPath.startsWith(resolvedBase + path.sep) || !fs.existsSync(fullPath)) {
      return res.status(404).json({ error: 'File missing on disk' });
    }

    if (req.query.download === '1') {
      res.setHeader(
        'Content-Disposition',
        `attachment; filename*=UTF-8''${encodeURIComponent(item.fileName)}`
      );
    }
    res.sendFile(fullPath);
  });

  app.delete('/api/items/:id', requireAuth, (req, res) => {
    const idx = history.findIndex((i) => i.id === req.params.id);
    if (idx === -1) return res.status(404).json({ error: 'Item not found' });
    const [removed] = history.splice(idx, 1);

    if (req.query.deleteFile === '1' && removed.kind === 'file') {
      const fullPath = path.resolve(config.inboxDir, removed.relativePath);
      const resolvedBase = path.resolve(config.inboxDir);
      if (fullPath.startsWith(resolvedBase + path.sep) && fs.existsSync(fullPath)) {
        try {
          fs.unlinkSync(fullPath);
        } catch {
          // ignore file unlink error
        }
      }
    }

    saveHistory(history);
    broadcast('item:deleted', { id: removed.id });
    res.json({ ok: true });
  });

  // Static PWA assets
  app.use(express.static(path.join(__dirname, 'public')));

  // WebSocket authentication & presence
  wss.on('connection', (ws, req) => {
    const auth = getAuthContext(req);
    if (!auth.authenticated) {
      ws.close(4401, 'Unauthorized');
      return;
    }

    const clientId = auth.isHost ? 'host' : auth.device.id;
    const label = auth.isHost ? 'Windows PC (Host)' : auth.device.name;
    clients.set(ws, { id: clientId, label, isHost: auth.isHost });

    ws.send(JSON.stringify({ type: 'presence', payload: getPresence() }));
    broadcast('presence', getPresence());

    ws.on('close', () => {
      clients.delete(ws);
      broadcast('presence', getPresence());
    });
  });

  return new Promise((resolve) => {
    server.listen(port, '0.0.0.0', () => {
      resolve({ server, app, port: server.address().port, config });
    });
  });
}

if (require.main === module) {
  startServer(DEFAULT_PORT).then(({ port, config }) => {
    const nets = getNetworkInterfaces(port);
    console.log('\n==================================================');
    console.log('  K50i Drop — Personal AirDrop is running!');
    console.log('==================================================');
    console.log(`  PC Dashboard : http://localhost:${port}`);
    console.log(`  Pairing PIN  : ${config.pin}`);
    console.log(`  Auto-save to : ${config.inboxDir}`);
    if (nets.length > 0) {
      console.log('\n  Phone URLs (open or scan QR on PC Dashboard):');
      for (const n of nets) {
        console.log(`   - [${n.kind}] ${n.url}`);
      }
    }
    console.log('==================================================\n');
  });
}

module.exports = { startServer };
