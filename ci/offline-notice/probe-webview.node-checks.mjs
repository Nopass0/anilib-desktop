import assert from 'node:assert/strict';
import {test} from 'node:test';
import {createServer} from 'node:http';
import {once} from 'node:events';
import {choose,locationOf,validate,selectLocalInspector,waitForLocalInspector,fixtureVisits,verifyDocumentOrigin} from './probe-webview.mjs';
const valid = {
 type:'page', url:'http://tauri.localhost/#/settings',
 webSocketDebuggerUrl:'ws://127.0.0.1:14781/devtools/page/ONLY_FIXTURE_1',
};
test('select one native Tauri page, not other pages or service workers',()=>{
 assert.equal(choose([valid,{...valid,type:'worker'},{...valid,url:'http://127.0.0.1:14781/'}],14781),valid);
 assert.throws(()=>choose([valid,valid],14781));
});
test('deny foreign debugger or application origin even if only candidate',()=>{
 for(const v of [
  {...valid,webSocketDebuggerUrl:'ws://localhost:14781/devtools/page/A'},
  {...valid,webSocketDebuggerUrl:'ws://127.0.0.1:14780/devtools/page/A'},
  {...valid,webSocketDebuggerUrl:'ws://127.0.0.1:14781/devtools/page/A?test=true'},
  {...valid,url:'https://tauri.localhost.example.test/#/settings'},
  {...valid,url:'http://someone@tauri.localhost/#/settings'},
  {...valid,webSocketDebuggerUrl:'ws://127.0.0.1:14781/'},
 ]) assert.throws(()=>choose([v],14781));
});
test('settings fixture state stays inside the hash of the same native origin',()=>{
 assert.equal(locationOf(valid,'available'),'http://tauri.localhost/#/settings?fixture=available');
 assert.equal(locationOf({...valid,url:'https://tauri.localhost/?fixture=available'},'default'),
  'https://tauri.localhost/#/settings');
 assert.throws(()=>locationOf({...valid,url:'https://example.test/'},'available'));
 assert.throws(()=>locationOf(valid,'https://example.test/'));
});
test('withdrawal can be followed by another notice without reloading the fixture',()=>{
 assert.deepEqual(fixtureVisits.slice(1,4),['available','withdrawn','available']);
 assert.equal(fixtureVisits.at(-1),'default');
 let origin;
 for(const _ of fixtureVisits) origin=verifyDocumentOrigin(origin,1234.5);
 assert.equal(origin,1234.5);
 assert.throws(()=>verifyDocumentOrigin(origin,1234.6),/reloaded/);
 assert.throws(()=>verifyDocumentOrigin(origin,undefined),/missing/);
});

test('available projection is informational only; default/withdrawn show no version',()=>{
 const text='Доступна версия 1.1.0\nСтабильный канал. Автоматическая установка выключена.';
 validate({text,controls:0,body:text},'available');
 for(const mode of ['default','withdrawn','unknown']){
  validate({text:null,controls:0,body:'Настройки'},mode);
  assert.throws(()=>validate({text:null,controls:1,body:'Настройки'},mode));
  assert.throws(()=>validate({text:null,controls:0,body:'Настройки 1.1.0'},mode));
 }
 assert.throws(()=>validate({text,controls:1,body:text},'available'));
 assert.throws(()=>validate({text,controls:0,body:text},'default'));
 assert.throws(()=>validate({text:text+' https://example.test',controls:0,body:text},'available'));
});

test('real loopback HTTP selection accepts bounded JSON and never follows redirects',async()=>{
 let mode='ok', unexpected=0;
 const server=createServer((req,res)=>{
   if(req.url!=='/json/list'){unexpected++;res.end('unexpected');return;}
   if(mode==='redirect'){res.writeHead(302,{Location:'/elsewhere'}).end();return;}
   if(mode==='size'){
     res.writeHead(200,{'Content-Type':'application/json'});
     res.write(' '.repeat(16000));
     res.end(' '.repeat(18000));
     return;
   }
   if(mode==='utf8'){res.end(Buffer.from([0xff]));return;}
   if(mode==='edge'||mode==='edge-over'){
     const json=JSON.stringify([{...valid,webSocketDebuggerUrl:
       `ws://127.0.0.1:${server.address().port}/devtools/page/ONLY_FIXTURE_1`}]);
     res.write(' '.repeat(16000));
     res.end(' '.repeat(32768+(mode==='edge-over'?1:0)-16000-json.length)+json);
     return;
   }
   res.setHeader('Content-Type','application/json');
   res.end(JSON.stringify([{...valid,webSocketDebuggerUrl:
     `ws://127.0.0.1:${server.address().port}/devtools/page/ONLY_FIXTURE_1`}]));
 });
 server.listen(0,'127.0.0.1');
 await once(server,'listening');
 const {port}=server.address();
 try{
   assert.equal((await selectLocalInspector(port)).url,valid.url);
   mode='redirect';
   await assert.rejects(selectLocalInspector(port));
   assert.equal(unexpected,0);
   mode='size';
   await assert.rejects(selectLocalInspector(port),/byte limit/);
   mode='edge';
   assert.equal((await selectLocalInspector(port)).url,valid.url);
   mode='edge-over';
   await assert.rejects(selectLocalInspector(port),/byte limit/);
   mode='utf8';
   await assert.rejects(selectLocalInspector(port),/utf-8/i);
 }finally{
   server.closeAllConnections();
   await new Promise((resolve,reject)=>server.close(error=>error?reject(error):resolve()));
 }
});

test('owned inspector can publish the native page after listening',async()=>{
 let count=0; let mode='startup';
 const server=createServer((req,res)=>{
   assert.equal(req.url,'/json/list');
   count++;
   const body={...valid,webSocketDebuggerUrl:
     `ws://127.0.0.1:${server.address().port}/devtools/page/ONLY_FIXTURE_1`};
   const state=mode==='startup'?[[],[{type:'page',url:'about:blank'}],
     [{...body,webSocketDebuggerUrl:undefined}],[body]][Math.min(count-1,3)]
     :mode==='duplicate'?[body,body]
     :mode==='wrong'?[{...body,webSocketDebuggerUrl:'ws://localhost:14781/devtools/page/A'}]:[];
   res.setHeader('Content-Type','application/json');
   res.end(JSON.stringify(state));
 });
 server.listen(0,'127.0.0.1');
 await once(server,'listening');
 try{
   const {port}=server.address();
   assert.equal((await waitForLocalInspector(port,2000)).url,valid.url);
   assert.equal(count,4);
   for(const bad of ['duplicate','wrong']){
     mode=bad;const before=count;
     await assert.rejects(waitForLocalInspector(port,1000),/exactly one/);
     assert.equal(count,before+1);
   }
   mode='empty';
   await assert.rejects(waitForLocalInspector(port,0),/publish a ready fixture page/);
 }finally{
   server.closeAllConnections();
   await new Promise((resolve,reject)=>server.close(error=>error?reject(error):resolve()));
 }
});
