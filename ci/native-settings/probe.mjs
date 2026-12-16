import assert from 'node:assert/strict';
import {setTimeout as sleep} from 'node:timers/promises';
import {pathToFileURL} from 'node:url';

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
    case 'edit': return {before: 3, after: 7};
    case 'reopen': return {before: 7, after: 7};
    default: throw new Error('use edit or reopen');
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
    const e = document.querySelector(${JSON.stringify(selector)});
    if (!e) return null;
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

async function probe(port, phase) {
  const {before, after} = phaseValues(phase);
  const entry = await until(
    async () => readyTarget(await readTargets(port), port), Boolean, 'owned Tauri page',
  );
  const slider = `input[type="range"][aria-label="${sliderLabel}"]`;
  await inspect(entry, async call => {
    const settingsLink = 'a[aria-label="Настройки"]';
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
    const read = () => evalValue(call, `(() => {
      const e=document.querySelector(${JSON.stringify(slider)});
      if(!location.hash.startsWith('#/settings') || !e) return null;
      const row=Array.from(document.querySelectorAll('span,div,label')).some(
        n => n.textContent.trim() === 'Параллельных соединений: ' + e.value);
      return row ? {value:Number(e.value), focused:document.activeElement===e, min:Number(e.min), max:Number(e.max)} : null;
    })()`);
    await until(read, v => v?.value === before && v.min === 1 && v.max === 12, `connection count ${before}`);
    if (phase === 'edit') {
      await evalValue(call, `document.querySelector(${JSON.stringify(slider)}).focus()`);
      await until(read, v => v?.value === before && v.focused, 'focused slider');
      for (let current=before; current<after; current++) {
        const key = {key:'ArrowRight', code:'ArrowRight', windowsVirtualKeyCode:39};
        await call('Input.dispatchKeyEvent', {type:'rawKeyDown', ...key});
        await call('Input.dispatchKeyEvent', {type:'keyUp', ...key});
        await until(read, v => v?.value === current + 1 && v.focused, 'native slider keyboard edit');
      }
    }
    await until(read, v => v?.value === after, `connection count ${after}`);
  });
  console.log(`ANILIB_CONNECTIONS_WEBVIEW_${phase.toUpperCase()}_${after}`);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  assert.equal(process.argv.length, 4, 'usage: node probe.mjs PORT edit|reopen');
  await probe(Number(process.argv[2]), process.argv[3]);
}
