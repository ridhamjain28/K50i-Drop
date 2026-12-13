const assert = require('assert');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { WebSocket } = require('ws');

async function run() {
  const tmpRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'k50i-drop-test-'));
  const dataDir = path.join(tmpRoot, 'data');
  const inboxDir = path.join(tmpRoot, 'inbox');
  process.env.K50I_DATA_DIR = dataDir;
  process.env.K50I_INBOX_DIR = inboxDir;

  const { startServer } = require('../server');
  const { server, port, config } = await startServer(0);
  const baseUrl = `http://127.0.0.1:${port}`;

  try {
    // 1. Health check
    const healthRes = await fetch(`${baseUrl}/api/health`);
    assert.strictEqual(healthRes.status, 200);
    const health = await healthRes.json();
    assert.strictEqual(health.ok, true);

    // 2. Host info (from localhost)
    const hostRes = await fetch(`${baseUrl}/api/host/info`);
    assert.strictEqual(hostRes.status, 200);
    const hostInfo = await hostRes.json();
    assert.strictEqual(hostInfo.pin, config.pin);
    assert.ok(Array.isArray(hostInfo.interfaces));

    // 3. Pairing: wrong PIN fails, right PIN succeeds
    const badPair = await fetch(`${baseUrl}/api/pair`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ pin: '000000' }),
    });
    assert.strictEqual(badPair.status, 401);

    const goodPair = await fetch(`${baseUrl}/api/pair`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ pin: config.pin, deviceName: 'Redmi K50i' }),
    });
    assert.strictEqual(goodPair.status, 200);
    const pairData = await goodPair.json();
    assert.ok(pairData.token);
    assert.strictEqual(pairData.device.name, 'Redmi K50i');

    // 4. Lock pairing blocks new attempts
    await fetch(`${baseUrl}/api/host/lock`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ locked: true }),
    });
    const lockedPair = await fetch(`${baseUrl}/api/pair`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ pin: config.pin }),
    });
    assert.strictEqual(lockedPair.status, 403);

    // 5. WebSocket connection + live text broadcast
    const ws = new WebSocket(`ws://127.0.0.1:${port}/ws`, {
      headers: { 'x-device-token': pairData.token },
    });
    const receivedEvent = new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error('WS timeout')), 4000);
      ws.on('message', (raw) => {
        const msg = JSON.parse(raw.toString());
        if (msg.type === 'item:added' && msg.payload.kind === 'text') {
          clearTimeout(timer);
          resolve(msg.payload);
        }
      });
    });

    await new Promise((resolve) => ws.on('open', resolve));

    const textRes = await fetch(`${baseUrl}/api/text`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        'x-device-token': pairData.token,
      },
      body: JSON.stringify({ text: 'https://example.com/test' }),
    });
    assert.strictEqual(textRes.status, 201);
    const wsItem = await receivedEvent;
    assert.strictEqual(wsItem.text, 'https://example.com/test');
    assert.strictEqual(wsItem.isUrl, true);
    ws.close();

    // 6. Streaming file upload + path traversal sanitization + download
    const form = new FormData();
    const payloadContent = 'Hello from Redmi K50i!';
    form.append(
      'files',
      new Blob([payloadContent], { type: 'text/plain' }),
      '../../nested/hello.txt'
    );
    const upRes = await fetch(`${baseUrl}/api/upload`, {
      method: 'POST',
      headers: { 'x-device-token': pairData.token },
      body: form,
    });
    assert.strictEqual(upRes.status, 201);
    const upData = await upRes.json();
    assert.strictEqual(upData.items.length, 1);
    const uploaded = upData.items[0];
    assert.strictEqual(uploaded.fileName, 'hello.txt');

    const savedOnDisk = path.join(inboxDir, uploaded.relativePath);
    assert.ok(savedOnDisk.startsWith(path.resolve(inboxDir)));
    assert.strictEqual(fs.readFileSync(savedOnDisk, 'utf8'), payloadContent);

    const dlRes = await fetch(`${baseUrl}/api/files/${uploaded.id}?download=1`, {
      headers: { 'x-device-token': pairData.token },
    });
    assert.strictEqual(dlRes.status, 200);
    assert.strictEqual(await dlRes.text(), payloadContent);

    console.log('ALL SMOKE TESTS PASSED');
  } finally {
    server.close();
    fs.rmSync(tmpRoot, { recursive: true, force: true });
  }
}

run().catch((err) => {
  console.error(err);
  process.exit(1);
});
