// Loads the web build like a phone would and checks the three open questions:
// load time, typing and what a screen reader can see.
// Usage: node web-check.cjs DIST_DIR OUT_DIR
const http = require('http'), fs = require('fs'), path = require('path'), zlib = require('zlib');
const { chromium } = require('playwright');
const [dist, out] = process.argv.slice(2);
const types = { '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm', '.json': 'application/json', '.png': 'image/png' };
let sent = 0;
const server = http.createServer((q, r) => {
  const file = path.join(dist, q.url === '/' ? 'index.html' : decodeURIComponent(q.url.split('?')[0]));
  if (!fs.existsSync(file)) return r.writeHead(404).end();
  const body = zlib.gzipSync(fs.readFileSync(file));
  sent += body.length;
  r.writeHead(200, { 'Content-Type': types[path.extname(file)] || 'application/octet-stream', 'Content-Encoding': 'gzip' }).end(body);
});
(async () => {
  fs.mkdirSync(out, { recursive: true });
  await new Promise(ok => server.listen(0, '127.0.0.1', ok));
  const url = `http://127.0.0.1:${server.address().port}/`;
  const browser = await chromium.launch();
  const result = {};
  for (const [name, mbps] of [['local', 0], ['20mbps', 20]]) {
    const page = await browser.newPage({ viewport: { width: 412, height: 915 }, deviceScaleFactor: 2, locale: 'en-GB' });
    page.on('pageerror', e => console.error('page error:', e.message));
    page.on('console', m => m.type() === 'error' && console.error('console:', m.text()));
    if (mbps) {
      const c = await page.context().newCDPSession(page);
      await c.send('Network.emulateNetworkConditions', { offline: false, latency: 40, downloadThroughput: mbps * 125000, uploadThroughput: mbps * 125000 });
    }
    sent = 0;
    const start = Date.now();
    await page.goto(url);
    const label = page.getByText('Waiting for you').or(page.getByLabel('Waiting for you')).first();
    await label.waitFor({ state: 'attached', timeout: 40000 }).catch(() => { result.note = 'no accessible text found'; });
    result[name] = { ms: Date.now() - start, gzip_mb: +(sent / 1e6).toFixed(2) };
    await page.waitForTimeout(500);
    await page.screenshot({ path: `${out}/web-${name}.png` });
    if (!mbps) {
      result.tree = await page.locator('body').ariaSnapshot().catch(e => e.message);
      const box = page.getByRole('textbox').first();
      if (await box.count()) {
        const b = await box.boundingBox();
        await page.mouse.click(b.x + b.width / 2, b.y + b.height / 2);
        await page.keyboard.type('Café £5 "quote" @home');
        await page.keyboard.press('Backspace');
        await page.waitForTimeout(400);
        result.typed = await page.locator('body').ariaSnapshot().then(t => t.includes('Café £5 "quote" @hom') || t.includes('Café £5 \\"quote\\" @hom'));
        await page.screenshot({ path: `${out}/web-typed.png` });
      }
      const allow = page.getByRole('button', { name: 'Allow once' });
      if (await allow.count()) {
        const b = await allow.boundingBox();
        await page.mouse.click(b.x + b.width / 2, b.y + b.height / 2);
        await page.waitForTimeout(700);
        result.approved = (await page.locator('body').ariaSnapshot()).includes('Working');
        await page.screenshot({ path: `${out}/web-working.png` });
      }
    }
    await page.close();
  }
  console.log(JSON.stringify(result, null, 1));
  await browser.close();
  server.close();
})();
