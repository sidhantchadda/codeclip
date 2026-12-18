// Exercise the actual CLI export in a browser without its run artifacts or network.
import assert from 'node:assert/strict';
import {pathToFileURL} from 'node:url';
const {chromium} = await import(process.env.PLAYWRIGHT_MODULE);
const browser = await chromium.launch({channel: process.env.PLAYWRIGHT_CHANNEL || 'chrome'});
try {
  const page = await browser.newPage({offline: true});
  const errors = [];
  page.on('pageerror', e => errors.push(e.message));
  page.on('request', req => {
    if (/^https?:/.test(req.url())) errors.push('External request: ' + req.url());
  });
  page.setDefaultTimeout(8000);
  await page.goto(pathToFileURL(process.argv[2]).href);
  await page.locator('.center-play').click();
  await page.waitForFunction(() => {
    const audio = document.querySelector('audio');
    return audio.currentTime > 0.25 && !audio.paused &&
      document.querySelector('.retry')?.style.transform.includes('translate');
  });
  assert.equal(await page.locator('.retry').textContent(), 'Retry queue');
  assert.deepEqual(errors, []);
} finally {
  await browser.close();
}
