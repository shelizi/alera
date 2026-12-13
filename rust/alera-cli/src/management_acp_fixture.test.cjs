'use strict';
const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const os=require('node:os');
const path=require('node:path');
const {spawnSync}=require('node:child_process');
const fixture=path.join(__dirname,'management_acp_fixture.cjs');
const nonce='0123456789abcdef0123456789abcdef';
const request=(id,method,params)=>({jsonrpc:'2.0',id,method,...(params===undefined?{}:{params})});
const initialize=(version='2025-06-18')=>request(1,'initialize',{protocolVersion:version});
const ready={jsonrpc:'2.0',method:'notifications/initialized'};
const list=(id=2)=>request(id,'tools/list');
const call=(id=3,args={})=>request(id,'tools/call',{name:'diagnostic_ping',arguments:args});
function run(input,catalog=null,isolatedAlias=null){
  const dir=fs.mkdtempSync(path.join(os.tmpdir(),'alera-mcp-fixture-'));
  try{
    const marker=path.join(dir,'evidence.txt');
    const bytes=Array.isArray(input)?Buffer.from(input.map(r=>JSON.stringify(r)).join('\n')+'\n'):input;
    const args=[fixture,marker,nonce];
    if(catalog){const file=path.join(dir,'catalog.json');fs.writeFileSync(file,JSON.stringify(catalog));args.push(file);}
    if(isolatedAlias)args.push(isolatedAlias);
    const result=spawnSync(process.execPath,args,{input:bytes,encoding:'utf8',timeout:10000,maxBuffer:256*1024,windowsHide:true});
    if(result.error)throw result.error;
    return {status:result.status,rows:result.stdout.trim().split('\n').filter(Boolean).map(JSON.parse),
      evidence:fs.existsSync(marker)?fs.readFileSync(marker,'utf8').trim().split('\n'):[]};
  }finally{fs.rmSync(dir,{recursive:true,force:true});}
}
test('normal negotiated handshake, listing and exact tool result',()=>{
  const r=run([initialize(),ready,list(),call()]);
  assert.equal(r.status,0);
  assert.equal(r.rows.length,3);
  assert.equal(r.rows[0].result.protocolVersion,'2025-06-18');
  assert.equal(r.rows[1].result.tools[0].name,'diagnostic_ping');
  assert.equal(r.rows[2].result.content[0].text,nonce);
  assert.deepEqual(r.evidence,['initialize','initialized','tools/list','tools/call:'+nonce]);
});
test('production-catalog mode allows only exact synthetic terminal lookup',()=>{
  const schema={type:'object',properties:{limit:{type:'integer'}},additionalProperties:false};
  const tools=[{name:'alera_list_terminals',inputSchema:schema,parameters:schema},...Array.from({length:31},(_,i)=>({name:'other_'+i,inputSchema:{type:'object'}}))];
  const r=run([initialize(),ready,list(),request(3,'tools/call',{name:'other_0',arguments:{}}),request(4,'tools/call',{name:'alera_list_terminals',arguments:{}}),request(5,'tools/call',{name:'alera_list_terminals',arguments:{limit:1}})],{tools});
  assert.equal(r.status,0);
  assert.deepEqual(r.rows[1].result.tools,tools);
  assert.deepEqual(r.rows.slice(2,4).map(x=>x.error.code),[-32602,-32602]);
  assert.equal(r.rows[4].result.content[0].text,nonce);
  assert.deepEqual(r.evidence,['initialize','initialized','tools/list','tools/call:'+nonce]);
});
test('approval-scoped synthetic alias accepts only one exact listed query',()=>{
  const alias='alera_list_terminals_test_fedcba9876543210';
  const catalog={tools:[{name:alias,inputSchema:{type:'object',properties:{limit:{type:'integer'}},additionalProperties:false}}]};
  const query=(id,name=alias,args={limit:1})=>request(id,'tools/call',{name,arguments:args});
  const r=run([initialize(),ready,query(2),list(3),query(4,'alera_list_terminals'),query(5,alias,{limit:2}),query(6),query(7)],catalog,alias);
  assert.equal(r.status,0);
  assert.equal(r.rows[1].error.code,-32600);
  assert.equal(r.rows[2].result.tools[0].name,alias);
  assert.equal(r.rows[3].error.code,-32602);
  assert.equal(r.rows[4].error.code,-32602);
  assert.equal(r.rows[5].result.content[0].text,nonce);
  assert.equal(r.rows[6].error.code,-32600);
  assert.deepEqual(r.evidence,['initialize','initialized','tools/list','tools/call:'+nonce]);
});
test('supported protocol and fallback for unknown requested version',()=>{
  assert.equal(run([initialize('2025-11-25')]).rows[0].result.protocolVersion,'2025-11-25');
  assert.equal(run([initialize('2099-01-01')]).rows[0].result.protocolVersion,'2025-06-18');
});
test('tools cannot be used before initialized notification',()=>{
  const r=run([list(7),initialize(),call(8),ready,list(9),call(10)]);
  assert.equal(r.rows[0].error.code,-32002);
  assert.equal(r.rows[2].error.code,-32002);
  assert.equal(r.rows[4].result.content[0].text,nonce);
  assert.equal(r.evidence.length,4);
});
test('duplicate initialize rejected; notifications never answered',()=>{
  const r=run([initialize(),initialize(),ready,ready,{jsonrpc:'2.0',method:'unknown'},list(),call()]);
  assert.equal(r.rows.length,4);
  assert.equal(r.rows[1].error.code,-32600);
  assert.equal(r.evidence.length,4);
});
test('unknown tool, extra arguments, null arguments and invalid cursor rejected',()=>{
  const r=run([initialize(),ready,request(2,'tools/call',{name:'unknown',arguments:{}}),call(3,{extra:true}),call(4,null),request(5,'tools/list',{cursor:'unknown'}),list(6),call(7)]);
  assert.deepEqual(r.rows.slice(1,5).map(x=>x.error.code),[-32602,-32602,-32602,-32602]);
  assert.equal(r.rows[6].result.content[0].text,nonce);
  assert.equal(r.evidence.length,4);
});
test('duplicate list and call do not append another marker',()=>{
  const r=run([initialize(),ready,list(2),list(3),call(4),call(5)]);
  assert.equal(r.rows.length,5);
  assert.equal(r.evidence.length,4);
});
test('invalid JSON, invalid UTF-8, response envelopes and invalid IDs',()=>{
  const r=run(Buffer.concat([Buffer.from('invalid\n'),Buffer.from([0xff,0x0a]),Buffer.from([JSON.stringify({jsonrpc:'2.0',method:'initialize',id:1,result:{}}),JSON.stringify(request(null,'ping')),JSON.stringify(initialize()),JSON.stringify(ready),JSON.stringify(list()),JSON.stringify(call())].join('\n')+'\n')]));
  assert.deepEqual(r.rows.slice(0,4).map(x=>x.error.code),[-32700,-32700,-32600,-32600]);
  assert.equal(r.status,0);
  assert.equal(r.evidence.length,4);
});
test('oversized ASCII frame fails before parsing',()=>{
  const r=run(Buffer.alloc(65537,0x61));
  assert.equal(r.status,3);assert.deepEqual(r.evidence,[]);assert.deepEqual(r.rows,[]);
});
test('UTF-8 byte limit is not a JavaScript string length limit',()=>{
  const r=run(Buffer.from('界'.repeat(22000)+'\n'));
  assert.equal(r.status,3);assert.deepEqual(r.evidence,[]);
});
test('unterminated final frame fails without creating evidence',()=>{
  const r=run(Buffer.from(JSON.stringify(initialize())));
  assert.equal(r.status,3);assert.deepEqual(r.evidence,[]);assert.deepEqual(r.rows,[]);
});
test('call without listing cannot mimic ordered list/call acceptance',()=>{
  const r=run([initialize(),ready,call(),list()]);
  assert.equal(r.rows[1].result.content[0].text,nonce);
  assert.deepEqual(r.evidence,['initialize','initialized','tools/call:'+nonce,'tools/list']);
});
