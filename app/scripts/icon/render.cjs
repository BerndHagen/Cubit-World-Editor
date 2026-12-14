// Electron main for make-icon.mjs: draws each size's SVG, side by side
// on one transparent offscreen page, takes one painted frame and cuts each
// size out of it as <size>.png. Not part of the app.
const { app, BrowserWindow } = require('electron');
const fs = require('node:fs');
const path = require('node:path');

const job = JSON.parse(fs.readFileSync(process.argv[process.argv.length - 1], 'utf8'));
const GAP = 8;

app.disableHardwareAcceleration();
app.whenReady().then(async () => {
  try {
    let x = GAP;
    const slots = job.sizes.map((size) => {
      const slot = { size, x, y: GAP };
      x += size + GAP;
      return slot;
    });
    const width = x;
    const height = Math.max(...job.sizes) + 2 * GAP;
    const body = slots
      .map((s) => job.svgs[s.size].replace('<svg ', `<svg width="${s.size}" height="${s.size}" style="position:absolute;left:${s.x}px;top:${s.y}px" `))
      .join('');
    const page = path.join(job.out, 'sizes.html');
    fs.writeFileSync(page, `<!doctype html><html><body style="margin:0;background:transparent;overflow:hidden">${body}</body></html>`);

    const win = new BrowserWindow({
      width,
      height,
      show: false,
      transparent: true,
      frame: false,
      useContentSize: true,
      webPreferences: { offscreen: { useSharedTexture: false }, javascript: false, zoomFactor: 1 },
    });
    win.webContents.setFrameRate(10);
    let frame = null;
    win.webContents.on('paint', (_event, _dirty, image) => {
      frame = image;
    });
    await win.loadFile(page);
    // Wait for a frame with every size drawn in it: a frame painted before the SVGs were drawn is
    // the page's size but clear, and would make blank icons.
    const drawn = (image) => {
      if (!image || image.isEmpty()) return false;
      const k = image.getSize().width / width;
      return slots.every((s) => {
        const pixels = image.crop({ x: Math.round(s.x * k), y: Math.round(s.y * k), width: Math.round(s.size * k), height: Math.round(s.size * k) }).toBitmap();
        for (let i = 3; i < pixels.length; i += 4) if (pixels[i] === 255) return true;
        return false;
      });
    };
    frame = null;
    for (let i = 0; i < 100 && !drawn(frame); i++) {
      win.webContents.invalidate();
      await new Promise((r) => setTimeout(r, 100));
    }
    if (!drawn(frame)) throw new Error('no frame with every size drawn was painted');
    const scale = frame.getSize().width / width;
    for (const s of slots) {
      const cut = frame.crop({ x: Math.round(s.x * scale), y: Math.round(s.y * scale), width: Math.round(s.size * scale), height: Math.round(s.size * scale) });
      const exact = scale === 1 ? cut : cut.resize({ width: s.size, height: s.size, quality: 'best' });
      fs.writeFileSync(path.join(job.out, `${s.size}.png`), exact.toPNG());
    }
    console.log(`painted at scale ${scale}`);
    win.destroy();
    app.exit(0);
  } catch (error) {
    console.error(error);
    app.exit(1);
  }
});
