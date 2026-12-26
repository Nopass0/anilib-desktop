// Numeric geometry for the visible, settled Settings-top fixture, not a screenshot
// or an assertion about offscreen Settings content. Coordinates are CSS pixels.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFileSync, writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';

const appearance = 'main#page .settings > #s-look + section.glass.panel';
const grid = appearance + ' > .settings-themes';
export const layoutSelectors = Object.freeze({
  rail: 'nav.rail',
  railSettings: 'nav.rail > a.rail-link.active[aria-label="Настройки"]',
  page: 'main#page',
  heading: 'main#page .settings > h1.h1',
  sectionNav: 'main#page .settings > nav.settings-nav',
  appearanceNav: 'main#page .settings > nav.settings-nav > a[href="#s-look"]',
  accountNav: 'main#page .settings > nav.settings-nav > a[href="#s-acc"]',
  appearancePanel: appearance,
  appearanceHeading: appearance + ' > .section-head',
  themeFilter: appearance + ' > .row > input[aria-label="Поиск темы"]',
  themeGrid: grid,
  firstTile: grid + ' > button.theme-tile:nth-child(1)',
  firstPreview: grid + ' > button.theme-tile:nth-child(1) > .theme-mock',
  secondTile: grid + ' > button.theme-tile:nth-child(2)',
  secondPreview: grid + ' > button.theme-tile:nth-child(2) > .theme-mock',
});

export function sampleSettingsLayout(selectors) {
  const bounds = {};
  let page;
  for (const [key,selector] of Object.entries(selectors)) {
    const nodes = document.querySelectorAll(selector);
    if (nodes.length !== 1 || getComputedStyle(nodes[0]).visibility !== 'visible') return null;
    const {x,y,width,height} = nodes[0].getBoundingClientRect();
    bounds[key] = {x,y,width,height};
    if (key === 'page') page = nodes[0];
  }
  if (!page || page.scrollTop !== 0 || page.scrollLeft !== 0) return null;
  const pageClip = {x:bounds.page.x+page.clientLeft,y:bounds.page.y+page.clientTop,
    width:page.clientWidth,height:page.clientHeight};
  return {viewport:[window.innerWidth,window.innerHeight],devicePixelRatio:window.devicePixelRatio,bounds,pageClip};
}

const fields = ['x','y','width','height'];
const epsilon = 0.125;
const tall = new Set(['appearancePanel','themeGrid']); // intentionally scroll past the viewport
function exactKeys(object,keys) {
  return object !== null && typeof object === 'object' &&
    Object.keys(object).length === keys.length && keys.every(key=>Object.hasOwn(object,key));
}
function rectValid(rect) {
  return exactKeys(rect,fields) && fields.every(key=>Number.isFinite(rect[key])) &&
    rect.width>0 && rect.height>0;
}
function inside(rect,clip,allowBottomClip=false) {
  return rect.x>=clip.x-epsilon && rect.y>=clip.y-epsilon &&
    rect.x+rect.width<=clip.x+clip.width+epsilon &&
    (allowBottomClip ? rect.y<clip.y+clip.height : rect.y+rect.height<=clip.y+clip.height+epsilon);
}
function visibleRect(rect,clip) {
  const x=Math.max(rect.x,clip.x), y=Math.max(rect.y,clip.y);
  return {x,y,width:Math.min(rect.x+rect.width,clip.x+clip.width)-x,
    height:Math.min(rect.y+rect.height,clip.y+clip.height)-y};
}

export function validateLayout(sample) {
  assert.ok(exactKeys(sample,['viewport','devicePixelRatio','bounds','pageClip']),'invalid Settings layout schema');
  assert.deepEqual(sample.viewport,[976,704],'unexpected actual Settings viewport');
  assert.equal(sample.devicePixelRatio,1,'unexpected Settings CSS pixel scale');
  assert.ok(exactKeys(sample.bounds,Object.keys(layoutSelectors)),'missing or extra Settings geometry');
  const client={x:0,y:0,width:976,height:704};
  assert.ok(rectValid(sample.pageClip) && rectValid(sample.bounds.page) &&
    inside(sample.pageClip,sample.bounds.page) && inside(sample.pageClip,client),'invalid Settings scroll clip');
  const visible={};
  for (const [key,rect] of Object.entries(sample.bounds)) {
    const clip=['rail','railSettings','page'].includes(key) ? client : sample.pageClip;
    assert.ok(rectValid(rect) && inside(rect,clip,tall.has(key)),'invalid or outside visible Settings element: '+key);
    visible[key]=visibleRect(rect,clip);
    assert.ok(rectValid(visible[key]),'empty visible Settings rectangle: '+key);
  }
  return {bounds:sample.bounds,pageClip:sample.pageClip,visible};
}

export function layoutReceipt(before,after,pngReceipt,pngSha,revision) {
  const a=validateLayout(before), b=validateLayout(after);
  assert.ok(/^[0-9a-f]{40}$/.test(revision)&&pngReceipt.revision===revision,'Settings/PNG revision mismatch');
  assert.ok(/^[0-9a-f]{64}$/.test(pngSha)&&pngReceipt.sha256===pngSha,'Settings/PNG hash mismatch');
  assert.deepEqual(pngReceipt.size,[976,704]);
  assert.equal(pngReceipt.dpi,96);
  for(const [key,value] of Object.entries({engine:'tauri',platform:'windows-2022',theme:'warm',
    fixture:'guest-settings-connections-3-v1',screen:'settings',phase:'settled-reduced-motion'})) {
    assert.equal(pngReceipt[key],value,'unexpected PNG receipt field: '+key);
  }
  function stable(left,right,key) {
    for(const field of fields) assert.ok(Math.abs(left[field]-right[field])<=epsilon,
      'Settings geometry changed: '+key+'.'+field);
  }
  stable(a.pageClip,b.pageClip,'pageClip');
  for(const key of Object.keys(layoutSelectors)) {
    stable(a.bounds[key],b.bounds[key],key);
    stable(a.visible[key],b.visible[key],key+'.visible');
  }
  return {schema:'anilib-settings-layout-geometry-v1',engine:'tauri',revision,pngSha256:pngSha,
    viewport:[976,704],dpi:96,devicePixelRatio:1,units:'css-pixel',platform:'windows-2022',
    theme:'warm',fixture:'guest-settings-connections-3-v1',screen:'settings',
    phase:'settled-reduced-motion',tolerance:epsilon,before:a,after:b};
}

if (process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  assert.equal(process.argv.length,6,'usage: node settings-layout-geometry.mjs BEFORE AFTER CAPTURE_DIR REVISION');
  const [,,beforePath,afterPath,dir,revision]=process.argv;
  const json=path=>JSON.parse(readFileSync(path,'utf8'));
  const sha=createHash('sha256').update(readFileSync(join(dir,'settings-client.png'))).digest('hex');
  const receipt=layoutReceipt(json(beforePath),json(afterPath),json(join(dir,'settings-client.json')),sha,revision);
  writeFileSync(join(dir,'settings-layout-geometry.json'),JSON.stringify(receipt),{flag:'wx'});
}
