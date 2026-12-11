const fs = require('node:fs');
const path = require('node:path');
const { spawn } = require('node:child_process');
const { chromium } = require('./.tmp-browser/node_modules/playwright');

const root = process.cwd();
const binary = path.join(root, '.tmp-target/release/logloom');
const fixtures = path.join(root, 'tests/fixtures');
const apiLog = path.join(fixtures, 'request-api.jsonl');
const workerLog = path.join(fixtures, 'request-worker.log');
const outputDir = path.join(root, '.browser-smoke-downloads');
fs.mkdirSync(outputDir, { recursive: true });

(async () => {
  if (!fs.existsSync(binary)) throw new Error(`binary not found: ${binary}`);
  const server = spawn(binary, [apiLog, workerLog, '--no-open'], {
    cwd: root,
    env: {
      ...process.env,
      LOGLOOM_BOOKMARKS: path.join(outputDir, 'bookmarks.json'),
      LOGLOOM_SAVED_SEARCHES: path.join(outputDir, 'saved-searches.json'),
    },
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  let log = '';
  server.stdout.on('data', (chunk) => { log += chunk.toString(); });
  server.stderr.on('data', (chunk) => { log += chunk.toString(); });
  let browser;
  try {
    const deadline = Date.now() + 15000;
    let url;
    while (Date.now() < deadline) {
      url = log.match(/http:\/\/127\.0\.0\.1:\d+\//)?.[0];
      if (url) break;
      if (server.exitCode !== null) throw new Error(`server exited early:\n${log}`);
      await new Promise((resolve) => setTimeout(resolve, 100));
    }
    if (!url) throw new Error(`server startup timed out:\n${log}`);

    browser = await chromium.launch({
      headless: true,
      executablePath: '/root/.cache/ms-playwright/chromium-1255/chrome-linux64/chrome',
    });
    const page = await browser.newPage({ acceptDownloads: true });
    const pageErrors = [];
    page.on('pageerror', (error) => pageErrors.push(error.message));
    await page.goto(url, { waitUntil: 'networkidle', timeout: 15000 });
    await page.locator('.request-trail-link[data-request-trail="checkout-17"]').first().click();
    await page.locator('#request-trail-status').getByText(/找到 4 条日志事件/).waitFor({ timeout: 10000 });
    const eventCards = page.locator('.request-trail-event');
    if (await eventCards.count() !== 4) throw new Error(`expected 4 request events, got ${await eventCards.count()}`);
    const timeline = await page.locator('#request-trail-events').innerText();
    for (const expected of ['request-api.jsonl · 第 1 行', 'request-worker.log · 第 1 行', 'request-worker.log · 第 3 行', '缺少可识别时间', '距上一事件 0.250 秒', '距上一事件 0.650 秒', '回调等待中']) {
      if (!timeline.includes(expected)) throw new Error(`timeline missing ${JSON.stringify(expected)}:\n${timeline}`);
    }
    if (timeline.includes('checkout-99')) throw new Error(`timeline leaked another request:\n${timeline}`);

    await page.locator('.request-trail-jump').first().click();
    await page.locator('#request-trail-status').getByText('已定位到原始日志行').waitFor({ timeout: 10000 });
    const locatedLog = await page.locator('#results-list .log-card').innerText();
    if (!locatedLog.includes('request-api.jsonl') || !locatedLog.includes('第 1 行') || !locatedLog.includes('网关接收支付请求')) {
      throw new Error(`source jump landed on the wrong log row:\n${locatedLog}`);
    }

    const downloadPromise = page.waitForEvent('download');
    await page.locator('#request-trail-export').click();
    const download = await downloadPromise;
    const exportPath = path.join(outputDir, download.suggestedFilename());
    await download.saveAs(exportPath);
    const exported = fs.readFileSync(exportPath, 'utf8');
    for (const expected of ['请求编号：checkout-17', '距上一事件 0.250 秒', '距上一事件 0.650 秒', '缺少可识别时间的事件', 'request-api.jsonl:3', 'request-worker.log:3']) {
      if (!exported.includes(expected)) throw new Error(`export missing ${JSON.stringify(expected)}:\n${exported}`);
    }
    if (exported.includes('checkout-99')) throw new Error(`export leaked another request:\n${exported}`);
    if (pageErrors.length) throw new Error(`browser page errors: ${pageErrors.join('; ')}`);
    console.log(JSON.stringify({
      browser: await browser.version(),
      timelineEvents: await eventCards.count(),
      intervals: ['0.250 秒', '0.650 秒'],
      jumpedTo: path.basename(apiLog) + ':1',
      exportFile: download.suggestedFilename(),
      exportBytes: Buffer.byteLength(exported),
    }, null, 2));
  } finally {
    if (browser) await browser.close();
    server.kill('SIGTERM');
    await new Promise((resolve) => {
      if (server.exitCode !== null) return resolve();
      server.once('exit', resolve);
      setTimeout(() => { server.kill('SIGKILL'); resolve(); }, 3000).unref();
    });
  }
})().catch((error) => { console.error(error.stack || error); process.exitCode = 1; });
