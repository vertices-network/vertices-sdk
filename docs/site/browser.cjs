const assert = require('node:assert/strict');
const { chromium } = require('playwright-core');

(async () => {
  const browser = await chromium.launch({channel: 'chrome'});
  try {
    const page = await browser.newPage({baseURL:'http://127.0.0.1:4321/'});
    const errors = [];
    page.on('pageerror', e => errors.push(e.message));
    page.on('response', r => { if (!r.ok() && r.status() >= 400) errors.push(r.url()); });
    page.setDefaultTimeout(10000);
    // Keep browser tests independent of the optional web font.
    await page.route('https://fonts.googleapis.com/**', route =>
      route.fulfill({ contentType: 'text/css', body: '' }));
    await page.goto('/');
    await page.getByRole('heading', {name:'Sign at the source. Verify anywhere.', exact:true}).waitFor();
    await page.getByText('674.6 B per reading').waitFor();
    assert(await page.locator('.brand img').evaluate(img => img.naturalWidth > 0));
    assert.equal(await page.locator('.cta a').first().evaluate(a =>
      getComputedStyle(a).backgroundColor), 'rgb(101, 94, 122)');
    assert.match(await page.locator('h1').evaluate(h => getComputedStyle(h).fontFamily), /Roboto/);
    await page.getByText('3 siblings · 144 B').waitFor();
    await page.getByRole('button',{name:'Select reading 5',exact:true}).click();
    await page.getByText('1 sibling · 48 B').waitFor();
    await page.locator('.explore').click();
    await page.getByText('1 sibling · 48 B').waitFor();
    await page.locator('#count').fill('256');
    await page.getByText('13.18 B per reading').waitFor();
    await page.getByText('8 siblings · 384 B').waitFor();
    await page.getByRole('checkbox').check();
    await page.getByText('Root mismatch').waitFor();
    await page.locator('#search').click();
    await page.getByRole('searchbox').fill('Observation inspector');
    await page.locator('#results a').first().click();
    await page.locator('.ok').waitFor();
    await page.locator('textarea').fill('temperature-celsius=22');
    await page.getByRole('checkbox').check();
    await page.getByText('Invalid signature').waitFor();
    await page.locator('.reset').click();
    await page.locator('.ok').waitFor();
    await page.setViewportSize({width:375,height:810});
    await page.locator('#menu').click();
    await page.locator('#sidebar').getByText('Benchmark explorer').click();
    await page.getByText('2.181×',{exact:false}).waitFor();
    await page.locator('select').selectOption('1');
    await page.getByText('2.072×',{exact:false}).waitFor();
    const theme = () => page.locator('html').getAttribute('data-theme');
    const before = await theme();
    await page.locator('#theme').click();
    assert.notEqual(await theme(), before);
    for (const slug of ['','merkle','hybrid','embedded','agents','api']) {
      await page.goto('/'+(slug ? slug+'/' : ''));
      if (!slug || slug === 'merkle') await page.locator('.ok').waitFor();
      assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth),slug);
    }
    await page.goto('/api/rust/vertices_core/index.html');
    assert(await page.locator('.vertices-home img').evaluate(img => img.naturalWidth > 0));
    assert.match(await page.locator('h1').first().evaluate(h => getComputedStyle(h).fontFamily), /Roboto/);
    assert.deepEqual(errors,[]);
  } finally {
    await browser.close();
  }
})().catch(err => {console.error(err); process.exitCode = 1;});
