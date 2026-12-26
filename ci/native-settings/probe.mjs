import assert from 'node:assert/strict';
import {setTimeout as sleep} from 'node:timers/promises';
import {pathToFileURL} from 'node:url';
import {writeFileSync} from 'node:fs';
import {selectors, sampleTitlebar, validateSample} from './titlebar-geometry.mjs';
import {layoutSelectors,sampleSettingsLayout,validateLayout} from './settings-layout-geometry.mjs';
import {navigationSelectors,sampleNavigation,visibleNavigationPoint,storageArrived,appearanceReturned} from './settings-navigation.mjs';

const origins = new Set(['http://tauri.localhost', 'https://tauri.localhost', 'tauri://localhost']);
const sliderLabel = 'Соединения';

export function localBase(port) {
  assert.ok(Number.isInteger(port) && port >= 1025 && port <= 65535, 'invalid ephemeral port');
  return `http://127.0.0.1:${port}`;
}

function nativePage(url) {
  const page = new URL(url);
  const origin = page.origin === 'null' ? `${page.protocol}//${page.host}` : page.origin;
  return origins.has(origin) && !page.username && !page.password;
}

function localDebugger(url, port) {
  const socket = new URL(url);
  const origin = localBase(port).replace('http:', 'ws:');
  return socket.origin === origin && !socket.username && !socket.password
    && /^\/devtools\/page\/[A-Za-z0-9_-]+$/.test(socket.pathname)
    && !socket.search && !socket.hash;
}

export function target(entries, port) {
  assert.ok(Array.isArray(entries));
  const candidates = entries.filter(entry => {
    try {
      return entry.type === 'page' && nativePage(entry.url)
        && localDebugger(entry.webSocketDebuggerUrl, port);
    } catch { return false; }
  });
  assert.equal(candidates.length, 1, 'expected one exact native Tauri page');
  return candidates[0];
}

export function readyTarget(entries, port) {
  assert.ok(Array.isArray(entries));
  const pages = entries.filter(entry => entry?.type === 'page');
  if (!pages.length) return null;
  assert.equal(pages.length, 1, 'expected a single native page during startup');
  const [page] = pages;
  const blank = page.url === 'about:blank';
  assert.ok(blank || nativePage(page.url), 'unexpected page during native startup');
  if (page.webSocketDebuggerUrl != null) {
    assert.ok(localDebugger(page.webSocketDebuggerUrl, port), 'unexpected native debugger endpoint');
  }
  if (blank || page.webSocketDebuggerUrl == null) return null;
  return target(pages, port);
}

export function phaseValues(phase) {
  switch (phase) {
    case 'capture':
    case 'capture-check':
    case 'navigation': return {before: 3, after: 3};
    case 'edit': return {before: 3, after: 7};
    case 'reopen': return {before: 7, after: 7};
    default: throw new Error('use capture, capture-check, edit or reopen');
  }
}

async function readTargets(port) {
  const response = await fetch(localBase(port) + '/json/list', {
    redirect: 'error', signal: AbortSignal.timeout(2000),
  });
  assert.ok(response.ok && response.body);
  const chunks = [];
  let size = 0;
  const reader = response.body.getReader();
  try {
    for (;;) {
      const {value, done} = await reader.read();
      if (done) break;
      size += value.byteLength;
      assert.ok(size <= 32768, 'inspect list is too large');
      chunks.push(value);
    }
  } finally {
    await reader.cancel().catch(() => {});
    reader.releaseLock();
  }
  return JSON.parse(new TextDecoder('utf-8', {fatal: true}).decode(Buffer.concat(chunks, size)));
}

async function inspect(entry, operation) {
  const ws = new WebSocket(entry.webSocketDebuggerUrl);
  const pending = new Map();
  let id = 0;
  try {
    await new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error('open timeout')), 2000);
      ws.addEventListener('open', () => { clearTimeout(timer); resolve(); }, {once: true});
      ws.addEventListener('error', () => { clearTimeout(timer); reject(new Error('open failed')); }, {once: true});
    });
    ws.addEventListener('message', event => {
      if (typeof event.data !== 'string' || event.data.length > 65536) return;
      let reply;
      try { reply = JSON.parse(event.data); } catch { return; }
      if (pending.has(reply.id)) pending.get(reply.id)(reply);
    });
    const call = (method, params) => new Promise((resolve, reject) => {
      const request = ++id;
      const timer = setTimeout(() => {
        pending.delete(request);
        reject(new Error(`inspect timeout: ${method}`));
      }, 2200);
      pending.set(request, reply => {
        clearTimeout(timer);
        pending.delete(request);
        if (reply.error) reject(new Error(`inspect command failed: ${method}`));
        else resolve(reply.result);
      });
      ws.send(JSON.stringify({id: request, method, params}));
    });
    return await operation(call);
  } finally { ws.close(); }
}

async function evalValue(call, expression) {
  const observed = await call('Runtime.evaluate', {expression, returnByValue: true});
  assert.ok(!observed.exceptionDetails, 'failed to inspect element');
  return observed.result.value;
}

async function until(observe, accepted, name) {
  const deadline = performance.now() + 10000;
  while (performance.now() < deadline) {
    const value = await observe();
    if (accepted(value)) return value;
    await sleep(100);
  }
  throw new Error(`did not observe ${name}`);
}

async function clickElement(call, selector) {
  const rect = await until(() => evalValue(call, `(() => {
    const entries = document.querySelectorAll(${JSON.stringify(selector)});
    if (entries.length !== 1) return null;
    const e = entries[0];
    e.scrollIntoView({block:'center'});
    const r = e.getBoundingClientRect();
    const x = r.x+r.width/2, y = r.y+r.height/2;
    return r.width && r.height && e.contains(document.elementFromPoint(x,y)) ? {x,y} : null;
  })()`), value => Number.isFinite(value?.x) && Number.isFinite(value?.y), selector);
  for (const type of ['mousePressed', 'mouseReleased']) {
    await call('Input.dispatchMouseEvent', {type, ...rect, button:'left', clickCount:1});
  }
}

export function settingsEntryFlags(value) {
  // Never print DOM contents, URLs, account values or the surrounding page.
  return Object.fromEntries(['ready', 'rail', 'settingsLink', 'onboarding', 'splash']
    .map(key => [key, value?.[key] === true]));
}

// Compare only synthetic non-default values. No account state or DOM text
// leaves the owned WebView2 process.
export function settingsRoute(hash) {
  return typeof hash === 'string' && hash.split('?')[0] === '#/settings';
}

// Visible layout boxes (not viewport intersection or pixel/occlusion proof).
export function rangeRendered(input, title, style = getComputedStyle) {
  const rendered = node => {
    if (!node) return false;
    const rect = node.getBoundingClientRect();
    return rect.width > 0 && rect.height > 0 && style(node).visibility === 'visible';
  };
  return rendered(input) && rendered(title);
}

export function sliderMatches(value, expected, min, max, step = 1) {
  return value?.value === expected && value.min === min && value.max === max
    && value.step === step && value.labelMatches === true && value.disabled === false
    && value.unique === true && value.rendered === true;
}

export function independentSettingsMatch(value) {
  return value?.theme === 'warm' && value.motion === 'reduced'
    && sliderMatches(value.cache, 17, 2, 100) && sliderMatches(value.seek, 13, 2, 60);
}

// A hide class begins the CSS transition; it does not prove that the
// startup overlay has finished painting. Require the actual computed end
// state on both sides of the native capture.
export function splashSettled(nodes, style = getComputedStyle) {
  if (nodes.length !== 1) return false;
  const node = nodes[0];
  const computed = style(node);
  return node.classList.contains('hide') && node.getAttribute('aria-hidden') === 'true'
    && computed.visibility === 'hidden' && computed.opacity === '0'
    && computed.pointerEvents === 'none';
}

export function captureReady(value) {
  return ['route', 'title', 'guest', 'top', 'fonts', 'unobstructed', 'splashSettled']
    .every(key => value?.[key] === true);
}

async function probe(port, phase, geometryPath, layoutPath) {
  const {before, after} = phaseValues(phase);
  const entry = await until(
    async () => readyTarget(await readTargets(port), port), Boolean, 'owned Tauri page',
  );
  const slider = `input[type="range"][aria-label="${sliderLabel}"]`;
  await inspect(entry, async call => {
    const settingsLink = 'a[aria-label="Настройки"]';
    if (phase !== 'capture-check' && phase !== 'navigation') {
    try {
      await clickElement(call, settingsLink);
    } catch (error) {
      const flags = await evalValue(call, `(() => ({
        ready: document.readyState === 'complete',
        rail: !!document.querySelector('nav.rail'),
        settingsLink: !!document.querySelector(${JSON.stringify(settingsLink)}),
        onboarding: !!document.querySelector('.onb-backdrop[aria-modal="true"]'),
        splash: !!document.querySelector('.splash:not(.hide)')
      }))()`).catch(() => null);
      console.error('Native Settings entry state:', JSON.stringify(settingsEntryFlags(flags)));
      throw error;
    }
    }
    const read = () => evalValue(call, `(() => {
      const route = ${settingsRoute.toString()};
      const rendered = ${rangeRendered.toString()};
      const entries=document.querySelectorAll(${JSON.stringify(slider)});
      if(!route(location.hash) || entries.length !== 1) return null;
      const e=entries[0];
      const titles=e.closest('.setting')?.querySelectorAll('.setting-title');
      const row=titles?.length === 1 ? titles[0] : null;
      return {value:Number(e.value), focused:document.activeElement===e, unique:true,
        min:Number(e.min), max:Number(e.max), step:Number(e.step),
        disabled:e.matches(':disabled'), rendered:rendered(e,row), labelMatches:row?.textContent.trim() === 'Параллельных соединений: ' + e.value};
    })()`);
    await until(read, v => sliderMatches(v, before, 1, 12), `connection count ${before}`);
    const readIndependent = () => evalValue(call, `(() => {
      const route = ${settingsRoute.toString()};
      const rendered = ${rangeRendered.toString()};
      if (!route(location.hash)) return null;
      const readRange = (label, unit) => {
        const entries = document.querySelectorAll('input[type="range"][aria-label="' + label + '"]');
        if (entries.length !== 1) return null;
        const e=entries[0];
        const titles=e.closest('.setting')?.querySelectorAll('.setting-title');
        const row=titles?.length === 1 ? titles[0] : null;
        return {value:Number(e.value), min:Number(e.min), max:Number(e.max), unique:true,
          step:Number(e.step), disabled:e.matches(':disabled'), rendered:rendered(e,row),
          labelMatches:row?.textContent.trim() === label + ': ' + e.value + ' ' + unit};
      };
      return {theme:document.documentElement.dataset.theme,
        motion:document.documentElement.dataset.motion,
        cache:readRange('Лимит кэша','ГБ'),seek:readRange('Шаг перемотки','с')};
    })()`);
    await until(readIndependent, independentSettingsMatch, 'independent cache, playback and motion settings');
    if (phase === 'edit') {
      await evalValue(call, `document.querySelector(${JSON.stringify(slider)}).focus()`);
      await until(read, v => sliderMatches(v, before, 1, 12) && v.focused, 'focused slider');
      for (let current=before; current<after; current++) {
        const key = {key:'ArrowRight', code:'ArrowRight', windowsVirtualKeyCode:39};
        await call('Input.dispatchKeyEvent', {type:'rawKeyDown', ...key});
        await call('Input.dispatchKeyEvent', {type:'keyUp', ...key});
        await until(read, v => sliderMatches(v, current + 1, 1, 12) && v.focused, 'native slider keyboard edit');
      }
    }
    await until(read, v => sliderMatches(v, after, 1, 12), `connection count ${after}`);
    await until(readIndependent, independentSettingsMatch, 'unchanged independent settings');
    if (phase === 'navigation') {
      const sample = () => evalValue(call, `(${sampleNavigation.toString()})(${JSON.stringify(navigationSelectors)})`);
      const initial = await until(sample, v => v?.scrollTop===0 && !!visibleNavigationPoint(v,'storage'), 'visible storage navigation link at top');
      const clickVisible = async (value, key) => {
        const point=visibleNavigationPoint(value,key);
        assert.ok(point, 'navigation target is not directly visible');
        for (const type of ['mousePressed','mouseReleased']) {
          await call('Input.dispatchMouseEvent', {type,...point,button:'left',clickCount:1});
        }
      };
      await clickVisible(initial,'storage');
      const storage = await until(sample, v => storageArrived(v,initial.scrollTop), 'visible storage heading and slider after actual click');
      await sleep(250);
      const settled = await sample();
      assert.ok(storageArrived(settled,initial.scrollTop) && settled.scrollTop===storage.scrollTop, 'Storage navigation did not settle');
      const appearanceLinkVisible = !!visibleNavigationPoint(settled,'appearance');
      // Record whether the sticky navigation is genuinely usable. Do not
      // synthesize a scroll or reposition the viewport before clicking it.
      assert.ok(appearanceLinkVisible, 'Appearance navigation link is not visible after Storage click');
      await clickVisible(settled,'appearance');
      const returned = await until(sample, v => appearanceReturned(v,settled.scrollTop), 'visible Appearance heading after actual click');
      await sleep(250);
      const final = await sample();
      assert.ok(appearanceReturned(final,settled.scrollTop) && final.scrollTop===returned.scrollTop, 'Appearance navigation did not settle');
      // Real keyboard path: the mouse leaves focus on the navigation link.
      // Tab through the same navigation row, then Enter moves focus to the
      // selected section heading and Tab continues into its first control.
      const focused = selector => evalValue(call, `(() => {
        const nodes=document.querySelectorAll(${JSON.stringify(selector)});
        return nodes.length===1 && document.activeElement===nodes[0];
      })()`);
      const key = async (key, windowsVirtualKeyCode) => {
        for (const type of ['rawKeyDown','keyUp']) {
          await call('Input.dispatchKeyEvent',{type,key,code:key,windowsVirtualKeyCode});
        }
      };
      await until(() => focused(navigationSelectors.appearance), Boolean, 'mouse focus stays on Appearance link');
      for (const id of ['ui','play','subs','clips','parallax','store']) {
        await key('Tab',9);
        await until(() => focused(`${navigationSelectors.nav} > a[href="#s-${id}"]`), Boolean, 'keyboard navigation link '+id);
      }
      await key('Enter',13);
      const keyboardStorage = await until(sample, v => storageArrived(v,final.scrollTop), 'keyboard Storage heading and slider visible');
      await until(() => focused(navigationSelectors.storageHeading), Boolean, 'keyboard focus on Storage heading');
      await key('Tab',9);
      await until(() => focused(navigationSelectors.storageSlider), Boolean, 'keyboard Tab reaches first Storage control');
      const afterTab = await until(sample, v => storageArrived(v,final.scrollTop) && !!visibleNavigationPoint(v,'appearance'), 'visible Appearance after keyboard Tab');
      await clickVisible(afterTab,'appearance');
      await until(sample, v => appearanceReturned(v,afterTab.scrollTop), 'return after keyboard navigation');
      await until(read, v => sliderMatches(v, after, 1, 12), 'unchanged connections after navigation');
      await until(readIndependent, independentSettingsMatch, 'unchanged independent settings after navigation');
      writeFileSync(geometryPath, JSON.stringify({schema:1,initialScroll:initial.scrollTop,
        storageScroll:settled.scrollTop,appearanceScroll:final.scrollTop,
        storageHeadingVisible:true,storageSliderVisible:true,appearanceLinkVisible,appearanceHeadingVisible:true,
        keyboardStorageScroll:keyboardStorage.scrollTop,keyboardHeadingFocused:true,keyboardTabFocused:true}), {flag:'wx'});
    }
    if (phase === 'capture' || phase === 'capture-check') {
      if (phase === 'capture') {
        // Fresh isolated route only; do not scroll/edit the post-capture check.
        await evalValue(call, `(() => {
          const page = document.querySelectorAll('main#page');
          if (page.length !== 1) return false;
          page[0].scrollTop=0; page[0].scrollLeft=0; window.scrollTo(0,0);
          return true;
        })()`);
      }
      const readCapture = () => evalValue(call, `(() => {
        const route = ${settingsRoute.toString()};
        const rendered = ${rangeRendered.toString()};
        const settled = ${splashSettled.toString()};
        const pages=document.querySelectorAll('main#page');
        const settings=document.querySelectorAll('main#page .settings');
        const titles=document.querySelectorAll('main#page .settings h1.h1');
        const page=pages.length===1 ? pages[0] : null;
        const title=titles.length===1 ? titles[0] : null;
        const guestRows=Array.from(document.querySelectorAll('main#page .settings .setting-title'))
          .filter(row=>row.textContent.trim()==='Вы не вошли');
        const guestButtons=guestRows.length===1 ? guestRows[0].closest('.setting')?.querySelectorAll('button') : null;
        const guest=guestButtons?.length===1 && guestButtons[0].textContent.trim()==='Войти';
        const tr=title?.getBoundingClientRect(), pr=page?.getBoundingClientRect();
        return {route:route(location.hash), title:settings.length===1 && title?.textContent.trim()==='Настройки' && rendered(title,title),
          guest:guest===true,
          top:!!(page && tr && pr && page.scrollTop===0 && page.scrollLeft===0 && window.scrollY===0 && window.scrollX===0
            && tr.top>=pr.top-1 && tr.bottom<=Math.min(pr.bottom,window.innerHeight)+1),
          fonts:document.fonts.status==='loaded',
          splashSettled:settled(document.querySelectorAll('.splash')),
          unobstructed:!document.querySelector('.onb-backdrop[aria-modal="true"],.splash:not(.hide),[role="dialog"][aria-modal="true"]')};
      })()`);
      await until(readCapture, captureReady, 'owned guest Settings top');
      await sleep(250);
      assert.ok(captureReady(await readCapture()), 'guest Settings top changed during settle');
      // No DOM text, attributes, account values or page URLs leave the fixture.
      const sample = validateSample(await evalValue(call,
        `(${sampleTitlebar.toString()})(${JSON.stringify(selectors)})`));
      writeFileSync(geometryPath, JSON.stringify(sample), {flag:'wx'});
      const layout=await evalValue(call,
        `(${sampleSettingsLayout.toString()})(${JSON.stringify(layoutSelectors)})`);
      validateLayout(layout);
      writeFileSync(layoutPath,JSON.stringify(layout),{flag:'wx'});
    }
  });
  console.log(`ANILIB_CONNECTIONS_WEBVIEW_${phase.toUpperCase()}_${after}`);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const phase = process.argv[3];
  const capture = phase === 'capture' || phase === 'capture-check';
  assert.equal(process.argv.length, capture ? 6 : phase==='navigation' ? 5 : 4,
    'usage: node probe.mjs PORT capture|capture-check TITLEBAR_SAMPLE SETTINGS_LAYOUT_SAMPLE or navigation NAVIGATION_RECEIPT or edit|reopen');
  await probe(Number(process.argv[2]), phase, process.argv[4], process.argv[5]);
}
