// Types into the web app on a slowed-down browser, and edits text the way
// people do. Usage: node typing.cjs HOST_PROGRAM WEB_FOLDER PORT [SLOWDOWN] [TIMES] [PART/OF]
const { spawn } = require('child_process'), fs = require('fs'), os = require('os'), path = require('path');
const { chromium } = require('playwright');
const [program, web, port, slow = 6, times = 6, part = '1/1'] = process.argv.slice(2);
const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'agenticremote-typing-'));
const TEXT = 'What does this "Café £5" file say, in two lines?';
const wait = ms => new Promise(ok => setTimeout(ok, ms));
const type = (p, t, delay) => p.keyboard.type(t, { delay });
const fast = gap => async p => { await type(p, TEXT, gap); return TEXT; };
const focused = () => {
  let e = document.activeElement;
  while (e?.shadowRoot?.activeElement) e = e.shadowRoot.activeElement;
  return !!e?.closest('.compose-backing-field');
};
const cases = {
  '10 ms between keys': fast(10), '40 ms between keys': fast(40), '100 ms between keys': fast(100),
  'replace everything, at once': async p => { await type(p, TEXT, 40); await p.keyboard.press('Control+A'); await p.keyboard.press('Backspace'); await type(p, 'bye now', 40); return 'bye now'; },
  'type over a selection': async p => { await type(p, TEXT, 40); await wait(300); await p.keyboard.press('Control+A'); await type(p, 'bye now', 40); return 'bye now'; },
  'go back and insert': async p => { await type(p, 'helo you', 40); for (let i = 0; i < 5; i++) await p.keyboard.press('ArrowLeft'); await wait(300); await type(p, 'l', 40); return 'hello you'; },
  'delete and retype': async p => { await type(p, 'hello', 40); for (let i = 0; i < 3; i++) await p.keyboard.press('Backspace'); await type(p, 'ron', 40); return 'heron'; },
  'three lines': async p => { for (const l of ['one', '', 'two']) { await type(p, l, 40); if (l !== 'two') await p.keyboard.press('Enter'); } return 'one\n\ntwo'; },
  'three lines, slowly': async p => { for (const k of ['o', 'n', 'Enter', 'Enter', 't', 'w']) { await p.keyboard.press(k); await wait(250); } return 'on\n\ntw'; },
  'a line in the middle': async p => { await type(p, 'onetwo', 40); await wait(300); for (let i = 0; i < 3; i++) await p.keyboard.press('ArrowLeft'); await wait(300); await p.keyboard.press('Enter'); await type(p, 'and ', 40); return 'one\nand two'; },
};
(async () => {
  const host = spawn(program, ['--data', dir, '--claude', path.resolve(program), // Any program with a version: no task is started.
     '--web', web, '--port', port], { stdio: ['ignore', 'pipe', 'inherit'] });
  process.on('exit', () => host.kill());
  let said = '';
  host.stdout.on('data', d => said += d);
  while (!/#pair=\S+/.test(said)) await wait(100);
  const browser = await chromium.launch({ env: { ...process.env, LC_ALL: 'C.UTF-8' } });
  const page = await (await browser.newContext({ viewport: { width: 412, height: 915 }, locale: 'en-GB' })).newPage();
  await page.goto(said.match(/http:\S+#pair=\S+/)[0]);
  const click = async l => { await l.waitFor({ state: 'attached' }); await wait(400); const b = await l.boundingBox(); await page.mouse.click(b.x + b.width / 2, b.y + b.height / 2); };
  await page.getByText('Nothing here yet').first().waitFor({ state: 'attached', timeout: 30000 });
  const errors = [];
  await page.addInitScript(() => {
    window.events = [];
    for (const k of ['pointerdown', 'pointerup', 'focusin', 'focusout', 'resize']) {
      addEventListener(k, e => events.push(`${Math.round(performance.now())}:${k}:${e.composedPath()[0].className || e.composedPath()[0].tagName}${e.clientY ? '@' + e.clientX + ',' + e.clientY : ''}`), true);
    }
  });
  page.on('pageerror', e => errors.push(e.message.split('\n')[0]));
  await (await page.context().newCDPSession(page)).send('Emulation.setCPUThrottlingRate', { rate: Number(slow) });
  let bad = 0, ready = 0;
  const [mine, parts] = part.split('/').map(Number);
  for (const [name, act] of Object.entries(cases).filter((_, i) => i % parts === mine - 1)) {
    let right = 0, example;
    for (let i = 0; i < times; i++) {
      // What was typed is saved, so start each time from nothing.
      await page.evaluate(() => { localStorage.removeItem('draft'); });
      await page.reload();
      await click(page.getByRole('button', { name: 'New task' }).first());
      const box = page.getByRole('textbox').first();
      await click(box);
      // Nobody types before the cursor appears.
      const began = Date.now();
      while (!(await page.evaluate(focused))) { 
        if (Date.now() - began > 5000) {
          if (fs.existsSync('shots')) await page.screenshot({ path: 'shots/typing-problem.png' });
          throw new Error(`${name}, try ${i + 1}: clicking the box did not put the cursor in it. ${await page.evaluate(() => events.join(' '))}`);
        }
        await wait(50);
      }
      ready = Math.max(ready, Date.now() - began);
      await wait(400);
      // What the box received, in case some of it goes missing.
      await page.evaluate(() => { window.heard = []; addEventListener('input', e => heard.push(e.inputType === 'insertText' ? e.data : e.inputType), true); });
      const want = await act(page);
      let got, kept;
      // What was typed is saved, which shows what the app would really send.
      for (let j = 0; j < 15 && !(got === want && kept === want); j++) {
        await wait(200);
        got = await box.textContent();
        kept = await page.evaluate(() => localStorage.getItem('draft'));
      }
      if (got === want && kept === want) right++; else example = { got, kept, heard: (await page.evaluate(() => heard.join(' '))).slice(-400), cursor: await page.evaluate(focused) };
      await page.evaluate(() => { localStorage.removeItem('draft'); });
    }
    if (right < times) bad++;
    console.log(`${right}/${times}  ${name}`, example ? JSON.stringify(example) : '');
  }
  console.log(`the cursor took up to ${ready} ms to appear`);
  if (errors.length) console.log(`${errors.length} errors, such as: ${errors[0]}`);
  await browser.close();
  host.kill();
  fs.rmSync(dir, { recursive: true, force: true });
  process.exitCode = bad || errors.length ? 1 : 0;
})().catch(e => { console.log(e.message.split('\n')[0]); process.exit(1); });
