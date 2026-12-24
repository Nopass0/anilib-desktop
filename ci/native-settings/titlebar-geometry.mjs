// Test-only numeric CSS-pixel bounds from the disposable native WebView2 page.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFileSync, writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';

export const selectors = Object.freeze({
  titlebar: '.titlebar',
  left: '.titlebar > .tb-left',
  brand: '.titlebar > .tb-left > .brand',
  back: '.titlebar > .tb-left > button[aria-label="Назад"]',
  forward: '.titlebar > .tb-left > button[aria-label="Вперёд"]',
  search: '.titlebar > .search',
  searchBox: '.titlebar > .search > .search-box',
  right: '.titlebar > .tb-right',
  random: '.titlebar > .tb-right > button[aria-label="Случайный тайтл"]',
  keys: '.titlebar > .tb-right > button[aria-label="Горячие клавиши"]',
  theme: '.titlebar .tb-right button.theme-trigger',
  guest: '.titlebar > .tb-right > button.btn.sm:not(.ghost)',
  windowControls: '.titlebar .win-controls',
  minimize: '.titlebar .win-controls > button[aria-label="Свернуть"]',
  maximize: '.titlebar .win-controls > button[aria-label="Развернуть"]',
  close: '.titlebar .win-controls > button[aria-label="Закрыть"]',
});

export function sampleTitlebar(selectors) {
  const bounds = {};
  for (const [key, selector] of Object.entries(selectors)) {
    const nodes = document.querySelectorAll(selector);
    if (nodes.length !== 1 || getComputedStyle(nodes[0]).visibility !== 'visible') return null;
    const {x,y,width,height} = nodes[0].getBoundingClientRect();
    bounds[key] = {x,y,width,height};
  }
  return {viewport:[window.innerWidth,window.innerHeight], devicePixelRatio:window.devicePixelRatio,bounds};
}

const fields = ['x','y','width','height'];
const epsilon = 0.125; // CSS subpixel rounding only, not an allowance for clipping.
function exactKeys(object, keys) {
  return object !== null && typeof object === 'object' &&
    Object.keys(object).length === keys.length && keys.every(key => Object.hasOwn(object,key));
}

export function validateSample(sample) {
  assert.ok(exactKeys(sample,['viewport','devicePixelRatio','bounds']), 'invalid titlebar sample schema');
  assert.deepEqual(sample.viewport,[976,704], 'unexpected actual WebView2 viewport');
  assert.equal(sample.devicePixelRatio,1,'unexpected actual CSS pixel scale');
  assert.ok(exactKeys(sample.bounds,Object.keys(selectors)), 'missing or extra titlebar geometry');
  for (const [key,rect] of Object.entries(sample.bounds)) {
    assert.ok(exactKeys(rect,fields) && fields.every(field => Number.isFinite(rect[field])),
      'invalid numeric titlebar rectangle: ' + key);
    assert.ok(rect.width > 0 && rect.height > 0 && rect.x >= -epsilon && rect.y >= -epsilon &&
      rect.x + rect.width <= 976 + epsilon && rect.y + rect.height <= 704 + epsilon,
      'titlebar rectangle outside client: ' + key);
  }
  return sample;
}

export function geometryReceipt(before, after, pngReceipt, pngSha, revision) {
  validateSample(before); validateSample(after);
  assert.ok(/^[0-9a-f]{40}$/.test(revision) && pngReceipt.revision === revision,
    'geometry/PNG revision mismatch');
  assert.ok(/^[0-9a-f]{64}$/.test(pngSha) && pngReceipt.sha256 === pngSha,
    'geometry/PNG hash mismatch');
  assert.deepEqual(pngReceipt.size,[976,704]);
  assert.equal(pngReceipt.dpi,96);
  for (const [key,value] of Object.entries({engine:'tauri',platform:'windows-2022',theme:'warm',
    fixture:'guest-settings-connections-3-v1',screen:'settings',phase:'settled-reduced-motion'})) {
    assert.equal(pngReceipt[key],value,'unexpected PNG receipt field: '+key);
  }
  for (const key of Object.keys(selectors)) for (const field of fields) {
    assert.ok(Math.abs(before.bounds[key][field]-after.bounds[key][field]) <= epsilon,
      'titlebar geometry changed: '+key+'.'+field);
  }
  // Copy only known trusted receipt fields and strict numeric samples.
  return {schema:'anilib-titlebar-geometry-v1', engine:'tauri', revision, pngSha256:pngSha,
    viewport:[976,704],dpi:96,devicePixelRatio:1,units:'css-pixel',platform:'windows-2022',
    theme:'warm',fixture:'guest-settings-connections-3-v1',screen:'settings',
    phase:'settled-reduced-motion',tolerance:epsilon,before:before.bounds,after:after.bounds};
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  assert.equal(process.argv.length,6,'usage: node titlebar-geometry.mjs BEFORE AFTER CAPTURE_DIR REVISION');
  const [, , beforePath,afterPath,dir,revision]=process.argv;
  const json=path=>JSON.parse(readFileSync(path,'utf8'));
  const sha=createHash('sha256').update(readFileSync(join(dir,'settings-client.png'))).digest('hex');
  const receipt=geometryReceipt(json(beforePath),json(afterPath),json(join(dir,'settings-client.json')),sha,revision);
  writeFileSync(join(dir,'titlebar-geometry.json'),JSON.stringify(receipt),{flag:'wx'});
}
