const { app, BrowserWindow, screen, ipcMain, Tray, Menu, shell, nativeImage } = require('electron');
const path = require('path');
const http = require('http');
const { startServer } = require('./server');

const PORT = Number(process.env.PORT) || 3456;
const BAR_WIDTH = 270;
const BAR_HEIGHT = 240;

let barWindow = null;
let tray = null;
let serverHandle = null;

function checkExistingServer(port) {
  return new Promise((resolve) => {
    const req = http.get(`http://127.0.0.1:${port}/api/health`, (res) => {
      res.resume();
      resolve(res.statusCode === 200);
    });
    req.on('error', () => resolve(false));
    req.setTimeout(800, () => {
      req.destroy();
      resolve(false);
    });
  });
}

async function ensureServerRunning() {
  const alreadyUp = await checkExistingServer(PORT);
  if (!alreadyUp) {
    serverHandle = await startServer(PORT);
  }
}

function getRightMiddleBounds() {
  const { workArea } = screen.getPrimaryDisplay();
  return {
    x: workArea.x + workArea.width - BAR_WIDTH,
    y: Math.round(workArea.y + (workArea.height - BAR_HEIGHT) / 2),
    width: BAR_WIDTH,
    height: BAR_HEIGHT,
  };
}

function createBarWindow() {
  const bounds = getRightMiddleBounds();
  barWindow = new BrowserWindow({
    ...bounds,
    frame: false,
    transparent: true,
    alwaysOnTop: true,
    skipTaskbar: true,
    resizable: false,
    hasShadow: false,
    focusable: false,
    webPreferences: {
      nodeIntegration: true,
      contextIsolation: false,
    },
  });

  barWindow.setAlwaysOnTop(true, 'screen-saver');
  barWindow.setVisibleOnAllWorkspaces(true, { visibleOnFullScreen: true });
  barWindow.loadFile(path.join(__dirname, 'edge-bar.html'));

  // Keep transparent area click-through when collapsed
  barWindow.setIgnoreMouseEvents(true, { forward: true });

  screen.on('display-metrics-changed', () => {
    if (barWindow && !barWindow.isDestroyed()) {
      barWindow.setBounds(getRightMiddleBounds());
    }
  });
}

function createTray() {
  const iconSvg = `<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32" viewBox="0 0 32 32"><rect width="32" height="32" rx="8" fill="#10b981"/><path d="M16 7v14m0-14l-5 5m5-5l5 5" stroke="#061217" stroke-width="3" stroke-linecap="round" stroke-linejoin="round" fill="none"/></svg>`;
  const icon = nativeImage.createFromDataURL(
    `data:image/svg+xml;base64,${Buffer.from(iconSvg).toString('base64')}`
  );
  tray = new Tray(icon);
  tray.setToolTip('K50i Drop — Edge Bar');
  const menu = Menu.buildFromTemplate([
    {
      label: 'Open K50i Drop Dashboard',
      click: () => shell.openExternal(`http://localhost:${PORT}`),
    },
    {
      label: 'Toggle Edge Bar',
      click: () => {
        if (!barWindow) return;
        if (barWindow.isVisible()) barWindow.hide();
        else barWindow.showInactive();
      },
    },
    { type: 'separator' },
    {
      label: 'Quit K50i Drop',
      click: () => app.quit(),
    },
  ]);
  tray.setContextMenu(menu);
  tray.on('double-click', () => shell.openExternal(`http://localhost:${PORT}`));
}

ipcMain.on('bar:set-ignore-mouse', (_event, ignore) => {
  if (!barWindow || barWindow.isDestroyed()) return;
  if (ignore) {
    barWindow.setIgnoreMouseEvents(true, { forward: true });
  } else {
    barWindow.setIgnoreMouseEvents(false);
  }
});

ipcMain.on('bar:open-dashboard', () => {
  shell.openExternal(`http://localhost:${PORT}`);
});

app.whenReady().then(async () => {
  await ensureServerRunning();
  createBarWindow();
  createTray();
});

app.on('window-all-closed', (e) => {
  e.preventDefault();
});

app.on('before-quit', () => {
  if (serverHandle?.server) {
    serverHandle.server.close();
  }
});
