import test from 'node:test';
import assert from 'node:assert/strict';
import {captureReady, independentSettingsMatch, localBase, phaseValues, rangeRendered, readyTarget, settingsEntryFlags, settingsRoute, sliderMatches, splashSettled, target} from './probe.mjs';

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


test('startup splash hide class alone cannot certify a native capture', () => {
  const node = (hidden=true, aria='true') => ({
    classList:{contains:key=>key==='hide' && hidden},
    getAttribute:key=>key==='aria-hidden' ? aria : null,
  });
  const complete={visibility:'hidden',opacity:'0',pointerEvents:'none'};
  const valid=node();
  assert.equal(splashSettled([valid],()=>complete),true);
  for (const invalid of [[],[valid,valid],[node(false)],[node(true,'false')]]) {
    assert.equal(splashSettled(invalid,()=>complete),false);
  }
  for (const changed of [{visibility:'visible'}, {opacity:'0.6'}, {opacity:'0.01'},
    {opacity:0}, {pointerEvents:'auto'}]) {
    assert.equal(splashSettled([valid],()=>({...complete,...changed})),false);
  }
});

test('capture phases are read-only and require all fixed guest/top readiness flags', () => {
  for (const phase of ['capture','capture-check']) assert.deepEqual(phaseValues(phase),{before:3,after:3});
  const ready={route:true,title:true,guest:true,top:true,fonts:true,unobstructed:true,splashSettled:true};
  assert.equal(captureReady(ready),true);
  for (const key of Object.keys(ready)) for (const value of [false,undefined,'true']) {
    assert.equal(captureReady({...ready,[key]:value}),false);
  }
  assert.equal(captureReady(null),false);
});

import {selectors,sampleTitlebar,validateSample,geometryReceipt} from './titlebar-geometry.mjs';
const rev='a'.repeat(40), sha='b'.repeat(64);
function fixtureGeometry() {
  return {viewport:[976,704],devicePixelRatio:1,bounds:Object.fromEntries(
    Object.keys(selectors).map((key,i)=>[key,{x:i*20+.125,y:4,width:18.25,height:28}]))};
}
const pngReceipt={engine:'tauri',revision:rev,sha256:sha,size:[976,704],dpi:96,
  platform:'windows-2022',theme:'warm',fixture:'guest-settings-connections-3-v1',
  screen:'settings',phase:'settled-reduced-motion'};
test('strict geometry and actual PNG linkage, allowing subpixel rounding',()=>{
  const a=fixtureGeometry(), b=structuredClone(a);
  b.bounds.search.x+=.0625;
  const receipt=geometryReceipt(a,b,pngReceipt,sha,rev);
  assert.equal(receipt.pngSha256,sha);
  assert.deepEqual(receipt.before,a.bounds);assert.deepEqual(receipt.after,b.bounds);
  assert.equal(receipt.units,'css-pixel');
  for(const [r,s,v] of [[pngReceipt,'c'.repeat(64),rev],[pngReceipt,sha,'d'.repeat(40)],
    [{...pngReceipt,dpi:120},sha,rev],[{...pngReceipt,fixture:'other'},sha,rev]]) {
    assert.throws(()=>geometryReceipt(a,b,r,s,v));
  }
  b.bounds.search.x+=.25;
  assert.throws(()=>geometryReceipt(a,b,pngReceipt,sha,rev),/geometry changed/);
});
test('geometry rejects malformed, missing, clipped and scaled bounds',()=>{
  for(const change of [
    s=>{delete s.bounds.guest},s=>{s.bounds.unknown={x:0,y:0,width:1,height:1}},
    s=>{s.bounds.search.width=0},s=>{s.bounds.search.x=NaN},s=>{s.bounds.search.x='1'},
    s=>{s.bounds.search.y=-.5},s=>{s.bounds.close.x=970},s=>{s.bounds.close.y=700},
    s=>{s.bounds.brand.secret='unexpected'},s=>{s.viewport=[1360,704]},
    s=>{s.devicePixelRatio=1.25},s=>{s.extra='unexpected'},
  ]) { const s=fixtureGeometry();change(s);assert.throws(()=>validateSample(s)); }
  const s=fixtureGeometry();s.bounds.search.x=-.0625;assert.equal(validateSample(s),s);
});
test('DOM sampler returns only numeric rectangles and refuses missing, duplicate or hidden elements',()=>{
  const rect={x:1,y:2,width:3,height:4,left:1,right:4,top:2,bottom:6};
  let mode='normal';
  const element={getBoundingClientRect:()=>rect, textContent:'do not export'};
  globalThis.document={querySelectorAll:selector=>selector!==selectors.guest || mode==='normal'
    ? [element] : mode==='duplicate' ? [element,element] : mode==='missing' ? [] : [element]};
  globalThis.window={innerWidth:976,innerHeight:704,devicePixelRatio:1};
  globalThis.getComputedStyle=()=>({visibility:mode==='hidden'?'hidden':'visible'});
  try {
    const observed=sampleTitlebar(selectors);
    assert.deepEqual(observed.bounds.guest,{x:1,y:2,width:3,height:4});
    assert.equal(JSON.stringify(observed).includes('do not export'),false);
    validateSample(observed);
    for(const value of ['missing','duplicate','hidden']) {mode=value;assert.equal(sampleTitlebar(selectors),null);}
  } finally {delete globalThis.document;delete globalThis.window;delete globalThis.getComputedStyle;}
});

import {layoutSelectors,sampleSettingsLayout,validateLayout,layoutReceipt} from './settings-layout-geometry.mjs';
function contentFixture() {
  const box=(x,y,width,height)=>({x,y,width,height});
  return {viewport:[976,704],devicePixelRatio:1,pageClip:box(60,40,900,664),bounds:{
    rail:box(0,40,60,664),railSettings:box(10,650,40,40),page:box(60,40,916,664),
    heading:box(68,58,840,30),sectionNav:box(68,105,840,68),
    appearanceNav:box(74,111,80,26),accountNav:box(74,141,70,26),
    appearancePanel:box(68,210,840,1600),appearanceHeading:box(85,227,806,26),
    themeFilter:box(85,267,194,36),themeGrid:box(85,313,806,1200),
    firstTile:box(85,313,150,122),firstPreview:box(85,313,150,86),
    secondTile:box(245,313,150,122),secondPreview:box(245,313,150,86),
  }};
}
test('Settings layout records genuine clipped panel/grid separately from full visible controls',()=>{
  const a=contentFixture(),b=structuredClone(a);
  b.bounds.themeFilter.x+=.0625;
  const r=layoutReceipt(a,b,pngReceipt,sha,rev);
  assert.equal(r.pngSha256,sha);
  assert.deepEqual(r.before.bounds.appearancePanel,a.bounds.appearancePanel);
  assert.equal(r.before.visible.appearancePanel.height,494);
  assert.equal(r.before.visible.themeGrid.height,391);
  assert.deepEqual(r.before.visible.themeFilter,a.bounds.themeFilter);
  assert.equal(r.before.pageClip.width,900);
  b.bounds.themeFilter.width+=1;
  assert.throws(()=>layoutReceipt(a,b,pngReceipt,sha,rev),/geometry changed/);
  assert.throws(()=>layoutReceipt(a,a,pngReceipt,'c'.repeat(64),rev),/hash mismatch/);
  assert.throws(()=>layoutReceipt(a,a,pngReceipt,sha,'d'.repeat(40)),/revision mismatch/);
  assert.throws(()=>layoutReceipt(a,a,{...pngReceipt,size:[1360,704]},sha,rev));
});
test('Settings layout rejects offscreen controls, invalid clips, nonfinite/missing data and wrong scale',()=>{
  for(const change of [
    s=>{delete s.bounds.firstPreview},s=>{s.bounds.extra={x:1,y:1,width:1,height:1}},
    s=>{s.bounds.themeFilter.x=59},s=>{s.bounds.themeFilter.width=1000},
    s=>{s.bounds.secondTile.y=650},s=>{s.bounds.themeGrid.y=710},
    s=>{s.bounds.heading.width=NaN},s=>{s.bounds.heading.width='100'},
    s=>{s.bounds.heading.secret='unexpected'},s=>{s.pageClip.width=917},
    s=>{s.pageClip.height=0},s=>{s.viewport=[1360,704]},s=>{s.devicePixelRatio=2}
  ]) {const s=contentFixture();change(s);assert.throws(()=>validateLayout(s));}
});
test('Settings DOM sampler requires unique visible nodes and top scroll; exports only numbers',()=>{
  const sample=contentFixture();
  let mode='ok';
  globalThis.document={querySelectorAll:selector=>{
    const key=Object.keys(layoutSelectors).find(k=>layoutSelectors[k]===selector);
    const node={getBoundingClientRect:()=>({...sample.bounds[key],secret:'not exported'}),
      scrollTop:mode==='scroll'?1:0,scrollLeft:0,clientLeft:0,clientTop:0,clientWidth:900,clientHeight:664};
    return key==='themeFilter' && mode==='missing'?[]:key==='themeFilter' && mode==='duplicate'?[node,node]:[node];
  }};
  globalThis.window={innerWidth:976,innerHeight:704,devicePixelRatio:1};
  globalThis.getComputedStyle=()=>({visibility:mode==='hidden'?'hidden':'visible'});
  try {
    const actual=sampleSettingsLayout(layoutSelectors);
    assert.deepEqual(actual,sample);
    assert.equal(JSON.stringify(actual).includes('not exported'),false);
    validateLayout(actual);
    for(const m of ['scroll','missing','duplicate','hidden']) {mode=m;assert.equal(sampleSettingsLayout(layoutSelectors),null);}
  } finally {delete globalThis.document;delete globalThis.window;delete globalThis.getComputedStyle;}
});

import {visibleNavigationPoint,storageArrived,appearanceReturned} from './settings-navigation.mjs';
test('navigation requires a visible hit point and a real scroll change, not just a rendered box',()=>{
  const pre={scrollTop:0,scrollLeft:0,storage:{x:44,y:52},appearance:{x:9,y:11}};
  assert.deepEqual(visibleNavigationPoint(pre,'storage'),{x:44,y:52});
  assert.equal(visibleNavigationPoint({...pre,scrollLeft:4},'storage'),null);
  assert.equal(visibleNavigationPoint({...pre,storage:null},'storage'),null);
  assert.equal(visibleNavigationPoint({...pre,storage:{x:NaN,y:4}},'storage'),null);
  assert.equal(visibleNavigationPoint(pre,'arbitrary'),null);
  const storage={...pre,scrollTop:1200,storageHeading:true,storageSlider:true};
  assert.equal(storageArrived(storage,0),true);
  for (const patch of [{scrollTop:0},{scrollLeft:3},{storageHeading:false},{storageSlider:false},{storageSlider:'true'}])
    assert.equal(storageArrived({...storage,...patch},0),false);
  assert.equal(appearanceReturned({...pre,scrollTop:22,appearanceHeading:true},1200),true);
  assert.equal(appearanceReturned({...pre,scrollTop:1200,appearanceHeading:true},1200),false);
  assert.deepEqual(phaseValues('navigation'),{before:3,after:3});
});

import {navigationSelectors,sampleNavigation} from './settings-navigation.mjs';
test('navigation sampler rejects covered targets and exports no DOM text',()=>{
  const old={document:globalThis.document,window:globalThis.window,location:globalThis.location,getComputedStyle:globalThis.getComputedStyle};
  const rect=(x,y,w,h)=>({left:x,top:y,right:x+w,bottom:y+h,width:w,height:h});
  const node=(r,textContent='')=>({getBoundingClientRect:()=>r,textContent,contains(el){return el===this;}});
  const page=Object.assign(node(rect(10,10,310,300)),{clientLeft:0,clientTop:0,clientWidth:310,clientHeight:300,scrollTop:0,scrollLeft:0,contains:()=>true});
  const nodes={page,nav:node(rect(15,15,300,35)),storage:node(rect(20,20,80,24),'Хранилище'),appearance:node(rect(105,20,80,24),'Оформление'),
    storageHeading:node(rect(20,80,200,24),'Хранилище и уведомления'),storageSlider:node(rect(20,120,140,20)),appearanceHeading:node(rect(20,160,140,20),'Оформление (40 тем)')};
  nodes.nav.contains=e=>[nodes.storage,nodes.appearance].includes(e);
  let covered=false;
  try {
    globalThis.window={innerWidth:320,innerHeight:310};globalThis.location={hash:'#/settings'};
    globalThis.getComputedStyle=()=>({visibility:'visible'});
    globalThis.document={querySelector:()=>null,querySelectorAll:selector=>{
      const key=Object.keys(navigationSelectors).find(k=>navigationSelectors[k]===selector);
      return key?[nodes[key]]:[];
    },elementFromPoint:(x,y)=>{
      if(covered && y>70 && y<110)return nodes.nav;
      return Object.values(nodes).find(e=>e!==page && e!==nodes.nav && (()=>{const r=e.getBoundingClientRect();return x>=r.left&&x<=r.right&&y>=r.top&&y<=r.bottom;})());
    }};
    const a=sampleNavigation(navigationSelectors);
    assert.deepEqual(a,{scrollTop:0,scrollLeft:0,storage:{x:60,y:32},appearance:{x:145,y:32},storageHeading:true,storageSlider:true,appearanceHeading:true});
    covered=true;assert.equal(sampleNavigation(navigationSelectors).storageHeading,false);
    nodes.storage.textContent='wrong';assert.equal(sampleNavigation(navigationSelectors).storage,null);
    globalThis.location.hash='#/settings-other';assert.equal(sampleNavigation(navigationSelectors),null);
  } finally {for(const [key,value] of Object.entries(old)){if(value===undefined)delete globalThis[key];else globalThis[key]=value;}}
});
