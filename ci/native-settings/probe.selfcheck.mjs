import test from 'node:test';
import assert from 'node:assert/strict';
import {captureReady, independentSettingsMatch, localBase, phaseValues, rangeRendered, readyTarget, settingsEntryFlags, settingsRoute, sliderMatches, target} from './probe.mjs';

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


const range = (value, min, max) => ({value,min,max,step:1,labelMatches:true,disabled:false,unique:true,rendered:true});
test('exact Settings route rejects prefix collisions', () => {
  for (const hash of ['#/settings','#/settings?tab=downloads']) assert.equal(settingsRoute(hash),true);
  for (const hash of ['#/settings-other','#/settings/unknown','#/home',null,7]) assert.equal(settingsRoute(hash),false);
});
test('slider contract needs exact bounds, step, enabled control, and own row label', () => {
  const valid = range(3,1,12);
  assert.equal(sliderMatches(valid,3,1,12), true);
  for (const changed of [{value:'3'}, {min:0}, {max:13}, {step:2}, {disabled:true},
      {labelMatches:false}, {labelMatches:'true'}, {unique:false}, {unique:undefined}, {rendered:false}, {rendered:undefined}, {rendered:'true'}]) {
    assert.equal(sliderMatches({...valid,...changed},3,1,12), false);
  }
  assert.equal(sliderMatches(null,3,1,12), false);
});

test('independent settings require exact non-default cache, seek, theme and reduced motion', () => {
  const fixture = {theme:'warm', motion:'reduced', cache:range(17,2,100), seek:range(13,2,60)};
  assert.equal(independentSettingsMatch(fixture), true);
  for (const changed of [{theme:'dark'}, {motion:'full'}, {cache:range(10,2,100)},
      {seek:range(10,2,60)}, {cache:range('17',2,100)}, {seek:null},
      {cache:{...fixture.cache,max:90}}, {seek:{...fixture.seek,step:5}},
      {cache:{...fixture.cache,labelMatches:false}}, {seek:{...fixture.seek,unique:false}}, {seek:{...fixture.seek,disabled:true}}, {cache:{...fixture.cache,rendered:false}}, {seek:{...fixture.seek,rendered:false}}]) {
    assert.equal(independentSettingsMatch({...fixture, ...changed}), false);
  }
  assert.equal(independentSettingsMatch(null), false);
});

test('range and own title must both participate in layout and be CSS-visible', () => {
  const node = (width=100,height=16,visibility='visible') => ({
    getBoundingClientRect: () => ({width,height}), visibility
  });
  const style = n => ({visibility:n.visibility});
  const visible = node();
  assert.equal(rangeRendered(visible,visible,style), true);
  for (const hidden of [null,node(0),node(100,0),node(100,16,'hidden'),node(100,16,'collapse')]) {
    assert.equal(rangeRendered(hidden,visible,style), false);
    assert.equal(rangeRendered(visible,hidden,style), false);
  }
});


test('capture phases are read-only and require all fixed guest/top readiness flags', () => {
  for (const phase of ['capture','capture-check']) assert.deepEqual(phaseValues(phase),{before:3,after:3});
  const ready={route:true,title:true,guest:true,top:true,fonts:true,unobstructed:true};
  assert.equal(captureReady(ready),true);
  for (const key of Object.keys(ready)) for (const value of [false,undefined,'true']) {
    assert.equal(captureReady({...ready,[key]:value}),false);
  }
  assert.equal(captureReady(null),false);
});
