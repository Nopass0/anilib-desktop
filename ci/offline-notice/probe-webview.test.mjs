import assert from 'node:assert/strict';
import {test} from 'node:test';
import {createServer} from 'node:http';
import {once} from 'node:events';
import {choose,locationOf,validate,selectLocalInspector} from './probe-webview.mjs';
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
