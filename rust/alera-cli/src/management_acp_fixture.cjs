'use strict';
// Isolated MCP fixture: one read-only tool, no runtime credentials,
// filesystem tools, shell commands, or network access.
const fs = require('node:fs');
const { TextDecoder } = require('node:util');
const marker = process.argv[2];
const nonce = process.argv[3];
const catalogFile = process.argv[4];
const isolatedAlias = process.argv[5];
if (!marker || !/^[a-f0-9]{32}$/.test(nonce || '')) process.exit(2);
if (isolatedAlias && (!catalogFile || !/^alera_list_terminals_test_[a-f0-9]{16}$/.test(isolatedAlias) || nonce.includes(isolatedAlias.slice(-16)))) process.exit(2);
// In production-catalog mode advertise the real wire schema, but never
// delegate a call to the Host. Only the synthetic terminal query is allowed.
let catalog = {tools:[{name:'diagnostic_ping',description:'Return an opaque random diagnostic token. No side effects outside the test evidence marker.',inputSchema:{type:'object',properties:{},additionalProperties:false},annotations:{readOnlyHint:true,destructiveHint:false}}]};
let allowedName = 'diagnostic_ping';
if (catalogFile) {
  try {
    const raw = fs.readFileSync(catalogFile, 'utf8');
    if (Buffer.byteLength(raw) > 64 * 1024) process.exit(2);
    catalog = JSON.parse(raw);
    if (!Array.isArray(catalog?.tools) || (isolatedAlias ? catalog.tools.length !== 1 : catalog.tools.length < 1 || catalog.tools.length > 256)) process.exit(2);
    const names = catalog.tools.map(t => t.name);
    if (names.some(n => typeof n !== 'string' || !n) || new Set(names).size !== names.length) process.exit(2);
    const matches = names.filter(n => isolatedAlias ? n === isolatedAlias : n === 'alera_list_terminals' || n === 'alera.list_terminals');
    if (matches.length !== 1) process.exit(2);
    allowedName = matches[0];
  } catch (_) { process.exit(2); }
}
const versions = new Set(['2024-11-05', '2025-03-26', '2025-06-18', '2025-11-25']);
const max = 64 * 1024;
const decoder = new TextDecoder('utf-8', { fatal: true });
let partial = Buffer.alloc(0);
let phase = 'new';
let listed = false;
let called = false;
let failed = false;

function send(id, result) {
  process.stdout.write(JSON.stringify({jsonrpc:'2.0',id,result})+'\n');
}
function error(id, code) {
  process.stdout.write(JSON.stringify({jsonrpc:'2.0',id,error:{code,message:'Diagnostic request rejected'}})+'\n');
}
function record(line) {
  // One marker per protocol transition. The Rust consumer requires the
  // expected order; a restart/foreign marker cannot produce acceptance.
  fs.appendFileSync(marker, line+'\n', {encoding:'utf8'});
}
const object = value => value !== null && typeof value === 'object' && !Array.isArray(value);
function receive(frame) {
  let req;
  try { req=JSON.parse(decoder.decode(frame)); } catch (_) { error(null,-32700); return; }
  if (!object(req) || req.jsonrpc !== '2.0' || typeof req.method !== 'string' ||
      Object.hasOwn(req,'result') || Object.hasOwn(req,'error')) {
    error(null,-32600); return;
  }
  if (!Object.hasOwn(req,'id')) {
    if (req.method==='notifications/initialized' && phase==='initialized') {
      phase='ready'; record('initialized');
    }
    return; // Notifications never get a JSON-RPC response.
  }
  if (typeof req.id !== 'string' && !Number.isSafeInteger(req.id)) {
    error(null,-32600); return;
  }
  if (req.method==='initialize') {
    if (phase!=='new') { error(req.id,-32600); return; }
    const version=req.params?.protocolVersion;
    if (!object(req.params) || typeof version!=='string' || !version) {
      error(req.id,-32602); return;
    }
    phase='initialized'; record('initialize');
    send(req.id,{protocolVersion:versions.has(version)?version:'2025-06-18',
      capabilities:{tools:{}},serverInfo:{name:'alera-diagnostic',version:'1.0.0'}});
    return;
  }
  if (req.method==='ping') { send(req.id,{}); return; }
  if (phase!=='ready') { error(req.id,-32002); return; }
  switch (req.method) {
    case 'tools/list':
      if (Object.hasOwn(req,'params') && (!object(req.params) ||
          (Object.hasOwn(req.params,'cursor') && req.params.cursor!==''))) {
        error(req.id,-32602); break;
      }
      if (!listed) { record('tools/list'); listed=true; }
      send(req.id,catalog);
      break;
    case 'tools/call': {
      if (!object(req.params)) { error(req.id,-32602); break; }
      const args=Object.hasOwn(req.params,'arguments')?req.params.arguments:{};
      const validArgs = object(args) && (catalogFile ? Object.keys(args).length===1 && args.limit===1 : Object.keys(args).length===0);
      if(req.params.name!==allowedName||!validArgs){
        error(req.id,-32602);break;
      }
      if(isolatedAlias && (!listed || called)){
        error(req.id,-32600);break;
      }
      if(!called){record('tools/call:'+nonce);called=true;}
      send(req.id,{content:[{type:'text',text:nonce}],isError:false});
      break;
    }
    default: error(req.id,-32601);
  }
}
function oversized() {
  failed=true;
  partial=Buffer.alloc(0);
  process.exitCode=3;
  process.stdin.destroy();
}
process.stdin.on('data', chunk=>{
  if(failed)return;
  let start=0;
  while(start<chunk.length){
    const newline=chunk.indexOf(10,start);
    const end=newline<0?chunk.length:newline;
    const length=end-start;
    if(partial.length+length>max){oversized();return;}
    const part=chunk.subarray(start,end);
    if(newline<0){
      partial=Buffer.concat([partial,part]);
      return;
    }
    const frame=partial.length?Buffer.concat([partial,part]):part;
    partial=Buffer.alloc(0);
    receive(frame);
    start=end+1;
  }
});
process.stdin.on('end',()=>{
  if(partial.length&&!failed){process.exitCode=3;}
  // Let stdout drain; process.exit(0) can discard the final response.
});
