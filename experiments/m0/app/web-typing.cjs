// Types into the web build at several speeds, and edits text the way people do.
// Every attempt uses a fresh page, so one failure cannot affect the next.
// Usage: node web-typing.cjs DIST_DIR speed|edit|clear
const http = require('http'), fs = require('fs'), path = require('path');
const { chromium } = require('playwright');
const [dist, mode] = process.argv.slice(2);
const types = { '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm' };
const server = http.createServer((q, r) => {
  const file = path.join(dist, q.url === '/' ? 'index.html' : decodeURIComponent(q.url));
  if (!fs.existsSync(file)) return r.writeHead(404).end();
  r.writeHead(200, { 'Content-Type': types[path.extname(file)] || 'application/octet-stream' }).end(fs.readFileSync(file));
});
const TEXT = 'Café £5 "quote" @home';
(async () => {
  await new Promise(ok => server.listen(0, '127.0.0.1', ok));
  const browser = await chromium.launch();
  const attempt = async (act) => {
    const page = await browser.newPage({ viewport: { width: 412, height: 915 }, locale: 'en-GB' });
    const errors = [];
    page.on('pageerror', e => errors.push(e.message));
    await page.goto(`http://127.0.0.1:${server.address().port}/`);
    const box = page.getByRole('textbox').first();
    await box.waitFor({ state: 'attached' });
    await page.waitForTimeout(400);
    const click = async l => { const b = await l.boundingBox(); await page.mouse.click(b.x + b.width / 2, b.y + b.height / 2); };
    await click(box);
    await page.waitForTimeout(400);
    const want = await act(page);
    await page.waitForTimeout(400);
    const got = await box.textContent();
    await click(page.getByRole('button', { name: 'Allow once' }));
    await page.waitForTimeout(600);
    const alive = (await page.locator('body').ariaSnapshot()).includes('Working');
    await page.close();
    return { right: got === want, got, alive, error: errors[0] };
  };
  const type = (page, t, delay) => page.keyboard.type(t, { delay });
  const cases = mode === 'speed'
    ? Object.fromEntries([0, 30, 60, 120, 200].map(d => [`${d} ms between keys`, async p => { await type(p, TEXT, d); return TEXT; }]))
    : mode === 'clear' ? Object.fromEntries([
        ['select all in an empty field, then type', async p => { await p.keyboard.press('Control+A'); await p.waitForTimeout(200); await type(p, TEXT, 60); return TEXT; }],
        ['backspace in an empty field, then type', async p => { await p.keyboard.press('Backspace'); await p.waitForTimeout(200); await type(p, TEXT, 60); return TEXT; }],
        ...[0, 50, 150].map(gap => [`clear long text and retype, ${gap} ms between steps`, async p => {
          await type(p, TEXT, 60); await p.waitForTimeout(300);
          await p.keyboard.press('Control+A'); await p.waitForTimeout(gap);
          await p.keyboard.press('Backspace'); await p.waitForTimeout(gap);
          await type(p, TEXT, 60); return TEXT;
        }]),
      ])
    : {
        'backspace one letter': async p => { await type(p, 'hello', 120); await p.keyboard.press('Backspace'); return 'hell'; },
        'move left and insert': async p => { await type(p, 'helo', 120); await p.keyboard.press('ArrowLeft'); await p.waitForTimeout(120); await type(p, 'l', 120); return 'hello'; },
        'select all and replace': async p => { await type(p, 'hello', 120); await p.keyboard.press('Control+A'); await p.waitForTimeout(120); await type(p, 'bye', 120); return 'bye'; },
        'select all, delete, type': async p => { await type(p, 'hello', 120); await p.keyboard.press('Control+A'); await p.waitForTimeout(120); await p.keyboard.press('Backspace'); await p.waitForTimeout(200); await type(p, 'bye', 120); return 'bye'; },
      };
  for (const [name, act] of Object.entries(cases)) {
    const runs = [];
    for (let i = 0; i < 4; i++) runs.push(await attempt(act));
    const bad = runs.find(r => !r.right || !r.alive);
    console.log(JSON.stringify({ name, right: runs.filter(r => r.right).length, still_working: runs.filter(r => r.alive).length, of: 4, example: bad }));
  }
  await browser.close();
  server.close();
})();
