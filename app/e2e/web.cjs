// Uses the web app the way a person would, against the real host program and a
// stand-in for Claude Code. The connection goes through a small proxy so it
// can be cut. Usage: node web.cjs HOST_PROGRAM FAKE_CLAUDE WEB_FOLDER SCREENSHOT_FOLDER [phone|wide]
const { execFileSync, spawn } = require('child_process');
const fs = require('fs'), net = require('net'), os = require('os'), path = require('path');
const { chromium } = require('playwright');
const [program, claude, web, shots, kind = 'phone'] = process.argv.slice(2);

const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'agenticremote-e2e-'));
const work = path.join(dir, 'work'), data = path.join(dir, 'data');
fs.mkdirSync(path.join(work, 'Photos'), { recursive: true });
fs.mkdirSync(shots, { recursive: true });
fs.writeFileSync(path.join(dir, 'note £5.txt'), 'hello from the phone');

const port = () => new Promise(ok => { const s = net.createServer().listen(0, '127.0.0.1', () => { const p = s.address().port; s.close(() => ok(p)); }); });
const wait = ms => new Promise(ok => setTimeout(ok, ms));

(async () => {
  const inner = await port(), outer = await port();
  const host = spawn(program, ['serve', '--data', data, '--claude', claude, '--web', web, '--port', inner, '--url', `http://localhost:${outer}`],
    { env: { ...process.env, HOME: work, USERPROFILE: work }, stdio: ['ignore', 'pipe', 'inherit'] });
  let said = '';
  host.stdout.on('data', d => said += d);
  const open = new Set();
  let cut = false;
  const proxy = net.createServer(a => {
    if (cut) return a.destroy();
    const b = net.connect(inner, '127.0.0.1');
    for (const s of [a, b]) { open.add(s); s.on('error', () => {}).on('close', () => { open.delete(s); a.destroy(); b.destroy(); }); }
    a.pipe(b).pipe(a);
  }).listen(outer, 'localhost');
  for (let i = 0; !/\/#pair=\S+/.test(said); i++) { if (i > 100) throw Error('the host did not start:\n' + said); await wait(100); }

  // Without a UTF-8 locale, Chromium on Linux cannot open files such as note £5.txt.
  const browser = await chromium.launch({ env: { ...process.env, LC_ALL: 'C.UTF-8' } });
  const errors = [];
  let page;
  try {
    page = await browser.newPage({ locale: 'en-GB', deviceScaleFactor: 2, viewport: kind === 'phone' ? { width: 412, height: 915 } : { width: 1280, height: 800 } });
    page.on('pageerror', e => errors.push(e.message));
    page.on('console', m => { if (m.type() === 'error' && !cut && !m.location().url.includes('fonts.gstatic.com')) errors.push(m.text()); });
    let n = 0;
    const shot = name => page.screenshot({ path: path.join(shots, `${kind}-${++n}-${name}.png`) });
    const click = async l => {
      await l.waitFor({ state: 'attached', timeout: 15000 });
      await wait(350); // Until things stop moving.
      const b = await l.boundingBox();
      await page.mouse.click(b.x + b.width / 2, b.y + b.height / 2);
    };
    const button = name => page.getByRole('button', { name, exact: typeof name === 'string' }).first();
    const see = (text, timeout = 15000) => page.getByText(text).first().waitFor({ state: 'attached', timeout });
    const type = async (box, text) => { await click(box); await wait(300); await page.keyboard.type(text, { delay: 50 }); await wait(200); };
    const step = async (name, f) => { const t = Date.now(); await f(); console.log(`ok  ${name} (${Date.now() - t} ms)`); };

    await step('the link pairs by itself', async () => {
      await page.goto(said.match(/http:\S+#pair=\S+/)[0]);
      await see('Nothing here yet', 30000);
      if (page.url().includes('pair')) throw Error('the code is still in the address bar');
      await shot('empty');
    });
    await step('start a task with a file, in another folder', async () => {
      await click(button('New task'));
      await type(page.getByRole('textbox').first(), 'ask for a file');
      const chooser = page.waitForEvent('filechooser');
      await click(button('Attach files'));
      await (await chooser).setFiles(path.join(dir, 'note £5.txt'));
      await see('note £5.txt');
      await click(button('Choose another'));
      await click(button('Photos'));
      await click(button('Use this folder'));
      await wait(500);
      await shot('new');
      await click(button('Start task'));
      await see('Claude wants to');
      await see('touch x');
      const mine = await page.locator('body').ariaSnapshot();
      if (mine.split('note £5.txt').length !== 2) throw Error('the message should be shown once');
      await shot('approval');
    });
    await step('answer while the connection is down', async () => {
      const before = await button('Allow once').boundingBox();
      cut = true;
      for (const s of open) s.destroy();
      await see('Not connected');
      await wait(500);
      // Or a tap could land on a different button from the one aimed at.
      const after = await button('Allow once').boundingBox();
      if (before.y !== after.y) throw Error(`the buttons moved by ${after.y - before.y} when the connection was lost`);
      await click(button('Allow once'));
      await wait(1000);
      await shot('offline');
      cut = false;
      await see(/behavior.*allow/);
      await see('Done');
      await shot('done');
    });
    await step('a question', async () => {
      await type(page.getByRole('textbox').first(), 'question');
      await click(button('Send'));
      await see('Tea?');
      await shot('question');
      await click(page.getByRole('radio', { name: 'Yes' }).first());
      await click(button('Send answer'));
      await see(/answers.*Tea/);
    });
    await step('stop', async () => {
      await wait(500);
      await type(page.getByRole('textbox').first(), 'slow');
      await click(button('Send'));
      await see('Working');
      await wait(500);
      await click(button('Stop'));
      await see('Stopped');
    });
    await step('a reload keeps the place and the unsent message', async () => {
      await type(page.getByRole('textbox').first(), 'not sent yet');
      await wait(600);
      await page.reload();
      await see(/answers.*Tea/, 30000);
      const text = await page.getByRole('textbox').first().textContent();
      if (text !== 'not sent yet') throw Error(`the draft is ${JSON.stringify(text)}`);
    });
    await step('settings', async () => {
      if (kind === 'phone') await click(button('Back'));
      await click(button('Computer and devices'));
      await see('This device');
      await shot('settings');
    });
    await step('removing the device on the computer signs it out', async () => {
      const id = execFileSync(program, ['devices', '--data', data]).toString().split(/\s/)[0];
      execFileSync(program, ['revoke', id, '--data', data]);
      await see('no longer paired', 25000);
      await shot('unpaired');
    });
    if (errors.length) throw Error('errors in the page:\n' + errors.join('\n'));
  } catch (e) {
    await page?.screenshot({ path: path.join(shots, `${kind}-problem.png`) });
    console.log(await page?.locator('body').ariaSnapshot());
    console.log(errors.join('\n'));
    console.log(e);
    process.exitCode = 1;
  } finally {
    await browser.close();
    proxy.close();
    for (const s of open) s.destroy();
    host.kill();
    fs.rmSync(dir, { recursive: true, force: true });
  }
})();
