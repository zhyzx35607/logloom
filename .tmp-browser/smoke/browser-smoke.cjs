const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const path = require('node:path');
const { spawn } = require('node:child_process');
const { chromium } = require('playwright');

(async () => {
  const root = path.resolve(__dirname, '../..');
  const binary = path.resolve(process.argv[2] || 'target/release/logloom');
  const apiLog = path.join(__dirname, 'api.log');
  const workerLog = path.join(__dirname, 'worker.log');
  const serverOutput = path.join(__dirname, 'server.log');
  const env = { ...process.env,
    LOGLOOM_BOOKMARKS: path.join(__dirname, 'bookmarks.json'),
    LOGLOOM_SAVED_SEARCHES: path.join(__dirname, 'searches.json'),
  };
  const out = require('node:fs').createWriteStream(serverOutput);
  const server = spawn(binary, [apiLog, workerLog, '--no-open'], { cwd: root, env, stdio: ['ignore', 'pipe', 'pipe'] });
  server.stdout.pipe(out);
  server.stderr.pipe(out);
  let browser;
  try {
    const startDeadline = Date.now() + 15000;
    let url;
    while (Date.now() < startDeadline) {
      const log = await fs.readFile(serverOutput, 'utf8').catch(() => '');
      const match = log.match(/http:\/\/127\.0\.0\.1:\d+\//);
      if (match) { url = match[0]; break; }
      if (server.exitCode !== null) throw new Error(`应用提前退出：${log}`);
      await new Promise(resolve => setTimeout(resolve, 100));
    }
    assert(url, '等待本地工作台启动超时');
    browser = await chromium.launch({ headless: true });
    const page = await browser.newPage({ acceptDownloads: true });
    await page.goto(url);
    await page.locator('.log-card').first().waitFor();
    const targetLink = page.locator('.request-trail-link[data-request-trail="req-42"]').first();
    await targetLink.waitFor();
    await targetLink.click();
    await page.locator('.request-trail-event').first().waitFor();

    const events = page.locator('.request-trail-event');
    assert.equal(await events.count(), 4, '应只汇总目标编号的三条有时间记录和一条无时间记录');
    const rawLines = await page.locator('.request-trail-raw').allTextContents();
    assert.deepEqual(rawLines, [
      '2026-12-12T10:00:00Z INFO request_id=req-42 收到请求',
      '2026-12-12T10:00:01Z DEBUG request_id=req-42 开始处理',
      '2026-12-12T10:00:03Z INFO request_id=req-42 返回成功',
      'INFO request_id=req-42 没有时间戳',
    ]);
    assert(rawLines.every(line => !line.includes('req-other')));
    const intervals = await page.locator('.request-trail-interval').allTextContents();
    assert.deepEqual(intervals, ['首条可识别时间', '距上一事件 1.000 秒', '距上一事件 2.000 秒', '不参与时间排序']);
    const locations = await page.locator('.request-trail-location').allTextContents();
    assert.deepEqual(locations, [
      `${apiLog} · 第 1 行`, `${workerLog} · 第 1 行`, `${apiLog} · 第 3 行`, `${apiLog} · 第 4 行`,
    ]);
    assert.match(await page.locator('.request-trail-group h3').allTextContents().then(x => x.join(' ')), /缺少可识别时间/);

    const downloadPromise = page.waitForEvent('download');
    await page.locator('#request-trail-export').click();
    const download = await downloadPromise;
    const exportPath = path.join(__dirname, 'export.txt');
    await download.saveAs(exportPath);
    const exported = await fs.readFile(exportPath, 'utf8');
    assert.match(exported, /距上一事件 1\.000 秒/);
    assert.match(exported, /距上一事件 2\.000 秒/);
    assert.match(exported, /缺少时间戳|没有时间戳|无时间/);
    assert.match(exported, new RegExp(workerLog.replace(/[.*+?^${}()|[\]\\]/g, '\\$&') + ':1'));

    await page.locator('.request-trail-jump').nth(1).click();
    await page.getByText('已定位到原始日志行，并载入前后上下文。').waitFor();
    const located = page.locator('.log-card').first();
    await located.waitFor();
    assert.equal(await located.locator('.log-source').getAttribute('title'), workerLog);
    assert.equal((await located.locator('.log-line').innerText()).trim(), '#1');
    console.log(JSON.stringify({ ok: true, events: rawLines.length, intervals, locations, export: path.basename(await download.path()) }));
  } finally {
    if (browser) await browser.close();
    server.kill('SIGTERM');
    await new Promise(resolve => server.once('exit', resolve));
    out.end();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
