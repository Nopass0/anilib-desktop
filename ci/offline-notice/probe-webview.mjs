import assert from 'node:assert/strict';
import {setTimeout as sleep} from 'node:timers/promises';
import {pathToFileURL} from 'node:url';

const nativeOrigins = new Set(['http://tauri.localhost','https://tauri.localhost','tauri://localhost']);
const localBase = port => {
  assert.ok(Number.isInteger(port) && port > 1024 && port < 65536);
  return `http://127.0.0.1:${port}`;
};
function origin(u) {
  return u.origin === 'null' ? `${u.protocol}//${u.host}` : u.origin;
}
export function choose(entries,port){
  const base=localBase(port);
  assert.ok(Array.isArray(entries));
  const pages=entries.filter((t)=>{
    try {
      const page=new URL(t.url), debug=new URL(t.webSocketDebuggerUrl);
      return t.type==='page' && nativeOrigins.has(origin(page)) && !page.username && !page.password && debug.origin===base.replace('http:','ws:')
        && /^\/devtools\/page\/[A-Za-z0-9_-]+$/.test(debug.pathname) && !debug.search && !debug.hash
        && !debug.username && !debug.password;
    } catch { return false; }
  });
  assert.equal(pages.length,1,'expect exactly one loopback native Tauri inspector page');
  return pages[0];
}
export function locationOf(t,mode) {
  assert.ok(['default','available','withdrawn','unknown'].includes(mode));
  const url=new URL(t.url);
  assert.ok(nativeOrigins.has(origin(url)) && !url.username && !url.password);
  url.search='';
  url.hash='/settings'+(mode==='default'?'':`?fixture=${mode}`);
  return url.href;
}
export const fixtureVisits = Object.freeze(['default', 'available', 'withdrawn', 'available', 'unknown', 'default']);

export function verifyDocumentOrigin(first, current) {
  assert.ok(Number.isFinite(current) && current > 0, 'missing fixture document time origin');
  if (first !== undefined) assert.equal(current, first, 'fixture unexpectedly reloaded');
  return current;
}

export function validate({text,controls,body},mode){
  assert.equal(controls,0);
  if(mode!=='available'){
    assert.equal(text,null);
    assert.ok(!body.includes('1.1.0'));
  }else {
    assert.ok(text.includes('Доступна версия 1.1.0'));
    assert.ok(text.includes('Автоматическая установка выключена.'));
    assert.ok(!/https?:\/\//.test(text));
  }
}
async function readLocalTargets(port){
  const base=localBase(port);
  const res=await fetch(base+'/json/list',{redirect:'error',signal:AbortSignal.timeout(2000)});
  assert.ok(res.ok && res.body, 'fixture inspector did not return a document');
  const maximum=32*1024;
  const stated=res.headers.get('content-length');
  const reader=res.body.getReader();
  const chunks=[];
  let size=0;
  try {
    if(stated!==null)assert.ok(/^\d+$/.test(stated) && Number(stated)<=maximum, 'fixture inspector document exceeds byte limit');
    for(;;){
      const {done,value}=await reader.read();
      if(done)break;
      size+=value.byteLength;
      assert.ok(size<=maximum,'fixture inspector document exceeds byte limit');
      chunks.push(value);
    }
  } finally {
    await reader.cancel().catch(()=>{});
    reader.releaseLock();
  }
  const entries=JSON.parse(new TextDecoder('utf-8',{fatal:true}).decode(Buffer.concat(chunks,size)));
  assert.ok(Array.isArray(entries), 'fixture inspector target list must be an array');
  return entries;
}
export async function selectLocalInspector(port){
  return choose(await readLocalTargets(port),port);
}
function startupOnly(entries){
  return entries.filter(t=>t?.type==='page').every(t=>{
    if(!t.url || t.url==='about:blank')return true;
    if(t.webSocketDebuggerUrl)return false;
    try{
      const url=new URL(t.url);
      return nativeOrigins.has(origin(url)) && !url.username && !url.password;
    }catch {return false;}
  });
}
export async function waitForLocalInspector(port,waitMs=15000){
  assert.ok(Number.isInteger(waitMs) && waitMs>=0 && waitMs<=15000);
  const end=performance.now()+waitMs;
  for(;;){
    const entries=await readLocalTargets(port);
    // The owned WebView2 can bind its inspector before publishing the page.
    // Retry only empty/blank or an otherwise valid page with no socket yet.
    // Never wait through a wrong debugger URL or accept an extra ready page.
    if(!startupOnly(entries))return choose(entries,port);
    const left=end-performance.now();
    assert.ok(left>0,'native inspector started but did not publish a ready fixture page');
    await sleep(Math.min(125,left));
  }
}
async function probe(port){
  const page=await waitForLocalInspector(port);
  const socket=new WebSocket(page.webSocketDebuggerUrl);
  let next=0;
  const listeners=new Map();
  const ready=new Promise((ok,fail)=>{
    const timeout=setTimeout(()=>fail(new Error('native inspector socket did not open')),2500);
    socket.addEventListener('open',()=>{clearTimeout(timeout);ok();},{once:true});
    socket.addEventListener('error',e=>{clearTimeout(timeout);fail(e);},{once:true});
  });
  socket.addEventListener('message',({data})=>{
    const event=JSON.parse(data);
    const pending=listeners.get(event.id);
    if(!pending)return;
    listeners.delete(event.id);
    if(event.error)pending.fail(new Error(event.error.message));else pending.ok(event.result);
  });
  const cdp=async(method,params={})=>{
    await ready;
    const id=++next;
    let timer;
    try{
      return await new Promise((ok,fail)=>{
        listeners.set(id,{ok,fail});
        timer=setTimeout(()=>fail(new Error(`native CDP timeout: ${method}`)),2500);
        socket.send(JSON.stringify({id,method,params}));
      });
    } finally {clearTimeout(timer);listeners.delete(id);}
  };
  try {
    await cdp('Page.enable');
    let documentOrigin;
    for(const mode of fixtureVisits){
      const expected=locationOf(page,mode);
      const nav=await cdp('Page.navigate',{url:expected});
      assert.ok(!nav.errorText,'local fixture navigation must succeed');
      const expires=Date.now()+10000;
      let result=null;
      while(Date.now()<expires){
        const ev=await cdp('Runtime.evaluate',{returnByValue:true,expression:`(()=>{
          const current=window.location.href;
          const ready=document.querySelector('main h1') || document.querySelector('h1');
          const notice=document.querySelector('aside[role="status"][aria-label="Версия AniLib"]');
          const body=document.body?.innerText??'';
          return {current,documentOrigin:performance.timeOrigin,ready:Boolean(ready),fixture:document.querySelector('[data-ani-offline-mode]')?.dataset.aniOfflineMode,text:notice?.innerText??null,
                  controls:notice?.querySelectorAll('button,a[href],form,input,select,textarea,[tabindex]').length??0,body};
        })()`});
        result=ev.result?.value;
        if(result?.current===expected && result.ready && result.fixture===mode && ((mode==='available')===(result.text!==null)))break;
        result=null;
        await new Promise(r=>setTimeout(r,125));
      }
      assert.ok(result,`settings fixture did not settle: ${mode}`);
      documentOrigin=verifyDocumentOrigin(documentOrigin,result.documentOrigin);
      validate(result,mode);
      console.log(`WebView notice contract: ${mode} OK`);
    }
  } finally {socket.close();}
}
if(process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href){
  probe(Number(process.argv[2])).catch(e=>{console.error(e.message);process.exitCode=1});
}
