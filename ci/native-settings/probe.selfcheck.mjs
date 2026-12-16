import test from 'node:test';
import assert from 'node:assert/strict';
import {localBase, phaseValues, readyTarget, settingsEntryFlags, target} from './probe.mjs';

const port = 38471;
const valid = {type:'page',url:'http://tauri.localhost/#/settings',
  webSocketDebuggerUrl:`ws://127.0.0.1:${port}/devtools/page/A1`};
test('selects a single loopback Tauri inspector', () => {
  assert.equal(target([{type:'worker'}, valid], port), valid);
  assert.throws(() => target([valid, valid], port));
  assert.throws(() => target([valid], port + 1));
});
test('rejects foreign, non-portable or ambiguous debugger locations', () => {
  for (const url of ['http://example.com/#/settings', 'http://user@tauri.localhost/#/settings']) {
    assert.throws(() => target([{...valid, url}], port));
  }
  for (const webSocketDebuggerUrl of [valid.webSocketDebuggerUrl + '?x=1',
      `ws://localhost:${port}/devtools/page/A1`,
      `ws://127.0.0.1:${port}/devtools/browser/A1`]) {
    assert.throws(() => target([{...valid, webSocketDebuggerUrl}], port));
  }
  for (const value of [80, 65536, '38471']) assert.throws(() => localBase(value));
});
test('reopened profile must already display seven and must not be edited', () => {
  assert.deepEqual(phaseValues('edit'), {before:3,after:7});
  assert.deepEqual(phaseValues('reopen'), {before:7,after:7});
  assert.throws(() => phaseValues('launch'));
});

test('only blank or incomplete owned pages are transient during startup', () => {
  assert.equal(readyTarget([], port), null);
  assert.equal(readyTarget([{...valid, url:'about:blank'}], port), null);
  assert.equal(readyTarget([{...valid, webSocketDebuggerUrl:undefined}], port), null);
  assert.equal(readyTarget([valid], port), valid);
  assert.throws(() => readyTarget([valid, {...valid, url:'about:blank'}], port));
  assert.throws(() => readyTarget([{...valid, url:'http://example.com'}], port));
  assert.throws(() => readyTarget([{...valid, url:'about:blank',
    webSocketDebuggerUrl:'ws://127.0.0.1:80/devtools/page/A1'}], port));
});

test('failed Settings entry logs only fixed boolean diagnostics', () => {
  assert.deepEqual(settingsEntryFlags({
    ready:true, rail:true, settingsLink:true, onboarding:true, splash:false,
    path:'/not-loggable', user:'not-loggable',
  }), {ready:true, rail:true, settingsLink:true, onboarding:true, splash:false});
  assert.deepEqual(settingsEntryFlags({ready:'true', rail:null}),
    {ready:false, rail:false, settingsLink:false, onboarding:false, splash:false});
});
