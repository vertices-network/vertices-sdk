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
    const gateway = page.locator('#gateway');
    await gateway.locator('.ok').waitFor();
    await gateway.locator('summary').click();
    const fingerprints = () => gateway.locator('code').allTextContents();
    const [original, archived] = await fingerprints();
    assert.equal(original,archived);
    await gateway.getByRole('button',{name:'Change reading'}).click();
    await gateway.locator('.bad').waitFor();
    assert.equal((await fingerprints())[0],original);
    assert.notEqual((await fingerprints())[1],original);
    await gateway.getByRole('button',{name:'Restore original'}).click();
    assert.deepEqual(await fingerprints(),[original,original]);
    await gateway.locator('.ok').waitFor();
    for (const selector of ['.scenarios','.stages']) {
      const buttons = page.locator(selector+' button');
      assert.equal(await buttons.count(),5);
      for (const button of await buttons.all()) {
        await button.click();
        assert.equal(await button.getAttribute('aria-pressed'),'true');
        const panel = page.locator(selector+' + .explanations li:visible');
        assert.equal(await panel.getAttribute('id'),await button.getAttribute('aria-controls'));
      }
    }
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
    await page.goto('/hashes/');
    await page.getByText('192 of 384 digest bits changed').waitFor();
    assert.equal(await page.locator('.bit-grid i').count(),384);
    await page.getByRole('button',{name:'Match original'}).click();
    assert.equal(await page.locator('.bit-grid .changed').count(),0);
    await page.getByRole('button',{name:'Add a trailing zero'}).click();
    await page.getByText('194 of 384 digest bits changed').waitFor();

    const answer = page.locator('.answer p');
    assert(await answer.isHidden());
    await page.locator('.answer summary').click();
    assert(await answer.isVisible());

    await page.goto('/merkle-trees/');
    const advance = page.getByRole('button',{name:'Next step'});
    for (const equation of ['H3–4 = SHA-384(0x01 || H3 || H4)',
                            'H1–4 = SHA-384(0x01 || H1–2 || H3–4)',
                            'Root = SHA-384(0x01 || H1–4 || H5)']) {
      await advance.click();
      assert.equal(await page.locator('.walk-formula').innerText(),equation);
    }
    const root = await page.locator('#walk .ok code').innerText();
    await page.getByRole('button',{name:'Select reading 5',exact:true}).click();
    await page.getByText('Step 0 of 1').waitFor();
    await advance.click();
    assert.equal(await page.locator('#walk .ok code').innerText(),root);

    await page.goto('/accumulator/');
    const stream = page.locator('#accumulator');
    const add = stream.getByRole('button',{name:'Add reading'});
    const precomputed = stream.getByText('Showing examples precomputed with the Rust SDK.');
    await add.waitFor();
    assert.equal(await precomputed.count(),0);
    assert.equal(await stream.locator('.occupied').count(),3);
    await add.click();
    assert.equal(await stream.locator('.occupied b').innerText(),'R1–8');
    await stream.getByRole('button',{name:'Jump to 255'}).click();
    assert.equal(await stream.locator('.occupied').count(),8);
    await add.click();
    assert.equal(await stream.locator('.occupied b').innerText(),'R1–256');
    const fullRoot = await stream.locator('.root-prefix').innerText();
    assert(await add.isDisabled());
    await stream.getByRole('button',{name:'Reset'}).click();
    assert.equal(await stream.locator('.occupied').count(),0);
    await stream.getByRole('slider').press('ArrowRight');
    assert.equal(await stream.locator('.occupied b').innerText(),'R1');
    assert.equal(await stream.locator('.stream-budget strong').first().innerText(),'434 B');

    // A cached older module can instantiate successfully but lack accumulate().
    // Also cover a browser unable to instantiate WebAssembly at all.
    const sdkUrl = /\/assets\/sdk\.js\?v=[0-9a-f]+$/;
    for (const stub of ['AGFzbQEAAAA=', '']) {
      await page.route(sdkUrl, route => route.fulfill({
        contentType: 'text/javascript', body: `const sdkBytes = "${stub}";`
      }));
      await page.reload();
      await precomputed.waitFor();
      await stream.getByRole('button',{name:'Jump to 255'}).click();
      await add.click();
      assert.equal(await stream.locator('.root-prefix').innerText(),fullRoot);
      await page.unroute(sdkUrl);
    }

    await page.goto('/post-quantum/');
    const sizes = page.getByRole('article').getByRole('table');
    await sizes.getByText('1,984 B',{exact:true}).waitFor();
    await sizes.getByText('3,373 B',{exact:true}).waitFor();
    const costs = page.locator('#pq-batch');
    await costs.getByText('45 B more',{exact:false}).waitFor();
    await costs.getByRole('slider').press('ArrowRight');
    await costs.getByText('19 B less',{exact:false}).waitFor();
    await costs.getByRole('button',{name:'256',exact:true}).click();
    await costs.getByText('13.18 B per reading',{exact:true}).waitFor();

    await page.goto('/signatures/');
    await page.getByLabel('ML-DSA-65 verifies').uncheck();
    await page.locator('#signature-rule .bad').waitFor();
    await page.locator('.reset').click();
    await page.locator('#signature-rule .ok').waitFor();

    await page.goto('/replay/');
    for (const [seq, verdict] of [[3,'Accept'],[3,'Reject'],[11,'Reject'],[6,'Accept'],[5,'Accept']]) {
      await page.getByRole('button',{name:String(seq),exact:true}).click();
      assert((await page.locator('#receiver strong').innerText()).startsWith(verdict));
    }
    assert.equal(await page.locator('.counted').count(),3);
    await page.locator('.reset').click();
    assert.equal(await page.locator('.counted').count(),0);

    await page.goto('/storage/');
    for (const [name, detail] of [['Nothing','RamJournal'],['Sequence only','CheckpointMismatch'],
      ['Every committed reading','FlashJournal'],['Records stored elsewhere','accumulator']]) {
      const choice = page.getByRole('button',{name,exact:true});
      await choice.click();
      assert.equal(await choice.getAttribute('aria-pressed'),'true');
      assert((await page.locator('.scenarios + .explanations li:visible').innerText()).includes(detail));
    }

    await page.goto('/secure-hardware/');
    for (const [name, detail] of [['New sensor board','JCOP'],['Existing SE050','MCU'],
      ['Platform with a TPM','QVault'],['Both keys isolated','non-exportable']]) {
      const option = page.getByRole('button',{name,exact:true});
      await option.click();
      assert.equal(await option.getAttribute('aria-pressed'),'true');
      const panel = page.locator('.scenarios + .explanations li:visible');
      assert.equal(await panel.getAttribute('id'),await option.getAttribute('aria-controls'));
      assert((await panel.innerText()).includes(detail));
    }

    for (const slug of ['','merkle','hybrid','embedded','storage','secure-hardware','agents','api','hashes','merkle-trees','accumulator','publication','post-quantum','signatures','replay']) {
      await page.goto('/'+(slug ? slug+'/' : ''));
      if (!slug || slug === 'merkle') await page.locator('#tree .ok').waitFor();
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
