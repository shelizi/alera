'use strict';
// Deterministic, opt-in ACP/terminal fixture. Never a production adapter.
// Runs only against the explicitly supplied private conformance workspace.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const readline = require('node:readline');
const http = require('node:http');
const {spawn} = require('node:child_process');
const {randomUUID} = require('node:crypto');
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
const mode = process.argv[2];

if (mode === '--terminal-echo') {
  const lines = readline.createInterface({input: process.stdin, output: process.stdout, terminal: true});
  const finish = () => { console.log('ALERA_FIXTURE_INTERRUPTED'); lines.close(); process.exit(0); };
  lines.on('SIGINT', finish);
  process.on('SIGINT', finish);
  lines.on('line', line => {
    if (line === 'fixture-exit') { lines.close(); return; }
    console.log('ALERA_FIXTURE_GOT:' + line);
  });
  console.log('ALERA_FIXTURE_READY');
} else if (mode === '--acp') {
  const workspace = path.resolve(process.argv[3]);
  const root = path.dirname(workspace);
  const piEntry = process.argv[4] ? path.resolve(process.argv[4]) : null;
  assert.equal(process.env.ALERA_TEST_ISOLATED_HOST, '1');
  assert.equal(fs.readFileSync(path.join(root,'management-input-fixture.marker'),'utf8'), 'isolated-host-conformance');
  const nativeId = randomUUID();
  function evidence(name, content) {
    const file=path.join(root,name);
    const temporary=file+'.tmp';
    fs.writeFileSync(temporary,content);
    fs.renameSync(temporary,file);
  }
  const send = value => process.stdout.write(JSON.stringify(value) + '\n');
  const reply = (id, result) => send({jsonrpc:'2.0',id,result});
  const update = text => send({jsonrpc:'2.0',method:'session/update',params:{sessionId:nativeId,update:{
    sessionUpdate:'agent_message_chunk',content:{type:'text',text}
  }}});
  let bridge;
  let seq = 0;
  let ready = false;
  const pending = new Map();
  function rpc(method, params) {
    return new Promise((resolve,reject) => {
      const id = ++seq;
      const timer = setTimeout(() => {pending.delete(id);reject(new Error('MCP timeout: '+method));}, 10000);
      pending.set(id,{resolve,reject,timer});
      bridge.stdin.write(JSON.stringify({jsonrpc:'2.0',id,method,params})+'\n');
    });
  }
  async function tool(name,args) {
    const result = await rpc('tools/call',{name,arguments:args});
    assert.equal(result.isError,false,'MCP tool failed: '+name);
    return result.structuredContent;
  }
  async function until(predicate, label) {
    const deadline = Date.now()+15000;
    while (Date.now()<deadline) {
      const value = await predicate();
      if (value) return value;
      await sleep(100);
    }
    throw new Error('Timed out: '+label);
  }
  async function delivered(action) {
    assert.ok(['queued','delivered'].includes(action.status),'Input was not accepted: '+action.status);
    return until(async () => {
      const receipt = await tool('alera.get_action_status',{actionId:action.actionId});
      if (['failed','uncertain'].includes(receipt.status)) throw new Error('Input failed: '+receipt.status);
      if (receipt.status === 'delivered') {
        assert.equal(receipt.result.ptyWriteCompleted,true);
        assert.equal(receipt.result.agentCompleted,false);
        return receipt;
      }
    },'PTY acknowledgement');
  }
  async function startBridge(server) {
    assert.equal(server.name,'alera-management');
    assert.equal(server.args[0],'mcp');
    assert.equal(server.args[1],'--runtime-dir');
    assert.equal(path.resolve(server.args[2]),root);
    assert.equal(server.args[3],'serve-management');
    bridge=spawn(server.command,server.args,{env:{...process.env,...Object.fromEntries(server.env.map(x=>[x.name,x.value]))},stdio:['pipe','pipe','ignore'],windowsHide:true});
    const lines=readline.createInterface({input:bridge.stdout});
    lines.on('line',line=>{
      const response=JSON.parse(line);
      const p=pending.get(response.id);
      if (!p) return;
      pending.delete(response.id);clearTimeout(p.timer);
      if(response.error)p.reject(new Error('MCP rejected request'));else p.resolve(response.result);
    });
    bridge.on('exit',()=>{
      for(const p of pending.values()){clearTimeout(p.timer);p.reject(new Error('MCP closed'));}
      pending.clear();
    });
    await rpc('initialize',{protocolVersion:'2025-06-18',capabilities:{},clientInfo:{name:'isolated-management-input-fixture',version:'1'}});
    bridge.stdin.write(JSON.stringify({jsonrpc:'2.0',method:'notifications/initialized'})+'\n');
    const catalog=await rpc('tools/list',{});
    for(const name of ['alera.propose_open_terminal','alera.propose_terminal_input','alera.read_terminal_output','alera.get_action_status']) {
      assert.ok(catalog.tools.some(x=>x.name===name),'Missing catalog tool: '+name);
    }
  }
  // Use a genuine Pi TUI, but a deterministic loopback-only model. This
  // proves actual process input and response delivery without using a login,
  // billing a provider, or granting tools to the model.
  async function exercisePi(input, output, target) {
    assert.ok(fs.statSync(piEntry).isFile(), 'Pi entry point missing');
    const home = path.join(root,'pi-agent-home');
    fs.mkdirSync(home,{recursive:true});
    const prompt = 'pi-input-'+randomUUID().replaceAll('-','');
    const response = 'PI_FIXTURE_REPLY_'+randomUUID().replaceAll('-','');
    let requests = 0;
    let endpointError;
    let stage = 'configure Pi';
    const server = http.createServer(async(req,res)=>{
      try{
        assert.equal(req.method,'POST');
        assert.equal(req.url,'/v1/chat/completions');
        let body='';
        for await(const chunk of req){body+=chunk;assert.ok(body.length<1024*1024);}
        const value=JSON.parse(body);
        assert.equal(value.model,'input-test');
        const user=value.messages.filter(m=>m.role==='user').at(-1);
        const content=typeof user.content==='string'?user.content:user.content.map(p=>p.text||'').join('');
        assert.equal(content.trim(),prompt,'Actual Pi provider request did not contain the exact submitted prompt');
        requests++;
        assert.equal(requests,1,'Duplicate Pi prompt');
        const chunk={id:'fixture',object:'chat.completion.chunk',created:Math.floor(Date.now()/1000),model:'input-test'};
        res.writeHead(200,{'Content-Type':'text/event-stream','Cache-Control':'no-cache'});
        res.write('data: '+JSON.stringify({...chunk,choices:[{index:0,delta:{role:'assistant',content:response},finish_reason:null}]})+'\n\n');
        res.write('data: '+JSON.stringify({...chunk,choices:[{index:0,delta:{},finish_reason:'stop'}],usage:{prompt_tokens:1,completion_tokens:1,total_tokens:2}})+'\n\n');
        res.end('data: [DONE]\n\n');
      }catch(error){
        endpointError=String(error.message).slice(0,300);
        if(!res.headersSent)res.writeHead(400);
        res.end();
      }
    });
    await new Promise((resolve,reject)=>{server.once('error',reject);server.listen(0,'127.0.0.1',resolve);});
    try{
      fs.writeFileSync(path.join(home,'models.json'),JSON.stringify({providers:{fixture:{
        baseUrl:'http://127.0.0.1:'+server.address().port+'/v1',api:'openai-completions',
        apiKey:'isolated-fixture',models:[{id:'input-test',name:'Input fixture model',reasoning:false,
          input:['text'],cost:{input:0,output:0,cacheRead:0,cacheWrite:0},contextWindow:8192,maxTokens:512}]
      }}}));
      const readyPath=path.join(home,'session-ready.txt');
      const dialogResult=path.join(home,'dialog-result.txt');
      const extension=path.join(home,'test-ready.ts');
      fs.writeFileSync(extension,'import {writeFileSync} from "node:fs";\nexport default function(pi){pi.on("session_start",async()=>{writeFileSync('+JSON.stringify(readyPath)+',"ready");});pi.registerCommand("alera-test-dialog",{description:"Isolated timed test dialog",handler:async(_args,ctx)=>{const answer=await ctx.ui.confirm("Test dialog","Automatically cancel",{timeout:5000});writeFileSync('+JSON.stringify(dialogResult)+',answer?"confirmed":"cancelled");}});}\n');
      // Use the actual production Alera Pi extension, with the private Host
      // endpoint injected by normal Terminal creation. No synthetic Hook POST.
      const managed=path.join(home,'alera-agent-status.ts');
      fs.copyFileSync(path.resolve(__dirname,'../../src/agent_status/integration_plugins/pi.ts'),managed);
      const command='"'+process.execPath+'" "'+piEntry+'" --agent-dir "'+home+'" --offline --no-session --no-tools --no-extensions --extension "'+managed+'" --extension "'+extension+'" --no-mcp --no-skills --no-prompt-templates --no-themes --no-context-files --no-approve --provider fixture --model input-test --tui-mode regular';
      fs.writeFileSync(path.join(workspace,'pi-test-launch.cmd'),'@echo off\r\n'+command+'\r\n');
      stage='start Pi';
      await delivered(await input('submit','.\\pi-test-launch.cmd'));
      // Use Pi's own session-start event, not a theme-dependent screen label.
      stage='session_start';
      await until(()=>fs.existsSync(readyPath),'actual Pi session ready');
      const presence=async()=> (await tool('alera.list_terminals',{limit:64})).items.find(item=>item.handle===target.handle);
      await until(async()=>{
        const agent=await presence();
        return agent?.agentType==='pi' && agent?.agentState==='done';
      },'verified native Pi initial idle Hook');
      await sleep(600);
      stage='submit prompt';
      const proposal=await input('submit',prompt);
      assert.equal(proposal.action.kind,'agentMessage','Recognized Pi must use the verified Agent input path');
      assert.equal(proposal.action.target.provider,'pi');
      assert.ok(proposal.action.target.conversationId);
      await delivered(proposal);
      stage='provider response';
      await until(async()=>{
        if(endpointError)throw new Error(endpointError);
        const text=(await output()).text.replace(/\x1b\[[0-?]*[ -/]*[@-~]/g,'');
        return requests===1 && text.includes(response);
      },'actual Pi prompt and local model response');
      await until(async()=> (await presence())?.agentState==='done','actual Pi settled Hook');
      stage='blocking Pi dialog';
      await delivered(await input('submit','/alera-test-dialog'));
      await until(async()=> (await presence())?.agentState==='waiting','actual Pi blocking UI Hook');
      for(const args of [{mode:'submit',text:'not-an-approval'},{mode:'submit',text:''}]){
        const blocked=await rpc('tools/call',{name:'alera.propose_terminal_input',arguments:{...target,...args}});
        assert.equal(blocked.isError,true,'Blocked UI must not receive Prompt or standalone Enter');
      }
      await until(()=>fs.existsSync(dialogResult),'timed dialog completion');
      assert.equal(fs.readFileSync(dialogResult,'utf8'),'cancelled');
      await until(async()=> (await presence())?.agentState==='done','Pi resumed after timed dialog');
      update('REAL_PI_DIALOG_GUARD_PASS');
      stage='quit Pi';
      await delivered(await input('submit','/quit'));
      await sleep(500);
      const proof=path.join(workspace,'pi-input-recovered.txt');
      await delivered(await input('submit','cmd.exe /d /c "echo pi-returned>pi-input-recovered.txt"'));
      await until(()=>fs.existsSync(proof)&&fs.readFileSync(proof,'utf8').trim()==='pi-returned','Pi returned to shell');
      update('REAL_PI_TUI_PROMPT_PASS');
      return requests;
    }catch(error){
      let tail='';
      try{tail=(await output()).text.replace(/\x1b\[[0-?]*[ -/]*[@-~]/g,'').replace(/[\x00-\x09\x0b-\x1f\x7f]/g,' ').slice(-800);}catch(_){}
      throw new Error(stage+' (requests='+requests+'): '+error.message+'; terminal tail: '+tail);
    }finally{
      server.closeAllConnections();
      await new Promise(resolve=>server.close(resolve));
    }
  }
  async function exercise() {
    const created=await tool('alera.propose_open_terminal',{workspaceId:'input-workspace'});
    assert.equal(created.status,'applied');
    const target={workspaceId:'input-workspace',tabId:created.result.tabId,handle:created.result.sessionId};
    assert.ok(target.tabId && target.handle);
    const input=(mode,text)=>tool('alera.propose_terminal_input',{...target,mode,text});
    const output=()=>tool('alera.read_terminal_output',{...target,maxBytes:8192});
    // A real shell command, limited to one file in the disposable workspace.
    // Verify the write on disk rather than mistaking terminal input echo for execution.
    const proof=path.join(workspace,'alera-input-proof.txt');
    await delivered(await input('type','cmd.exe /d /c "echo managed-input-proof>alera-input-proof.txt"'));
    await sleep(250);
    assert.equal(fs.existsSync(proof),false,'type unexpectedly submitted the command');
    await delivered(await input('submit',''));
    await until(()=>fs.existsSync(proof) && fs.readFileSync(proof,'utf8').trim()==='managed-input-proof','separate Enter execution');
    update('REAL_PTY_TYPE_ENTER_PASS');
    // Launch a deterministic custom interactive Agent, not an actual Pi/LLM.
    await delivered(await input('submit','node "'+__filename+'" --terminal-echo'));
    await until(async()=>{const page=await output();return page.text.includes('ALERA_FIXTURE_READY');},'custom process ready');
    const payload='message-'+randomUUID();
    await delivered(await input('submit',payload));
    await until(async()=>{
      const page=await output();
      assert.equal(page.untrustedOutput,true);
      assert.equal(page.taskSuccessVerified,false);
      return page.text.includes('ALERA_FIXTURE_GOT:'+payload);
    },'custom process received prompt');
    update('REAL_CUSTOM_AGENT_INPUT_PASS');
    await delivered(await input('interrupt',''));
    await until(async()=> (await output()).text.includes('ALERA_FIXTURE_INTERRUPTED'),'custom process interrupted');
    // A separate shell operation proves it can still accept input.
    const recovered=path.join(workspace,'alera-input-recovered.txt');
    await delivered(await input('submit','cmd.exe /d /c "echo recovered>alera-input-recovered.txt"'));
    await until(()=>fs.existsSync(recovered)&&fs.readFileSync(recovered,'utf8').trim()==='recovered','shell recovered');
    const piRequests=piEntry?await exercisePi(input,output,target):0;
    evidence('management-input-proof.json',JSON.stringify({typeEnter:true,customPrompt:true,interrupt:true,recovered:true,piRequests,tabId:target.tabId,handle:target.handle}));
    update('REAL_PTY_INTERRUPT_RECOVERY_PASS');
  }
  async function receive(request) {
    try {
      if(request.method==='initialize'){
        reply(request.id,{protocolVersion:1,agentCapabilities:{loadSession:false}});
      }else if(request.method==='session/new'){
        assert.equal(path.dirname(path.resolve(request.params.cwd)),root);
        assert.equal(request.params.mcpServers.length,1);
        await startBridge(request.params.mcpServers[0]);ready=true;
        reply(request.id,{sessionId:nativeId});
      }else if(request.method==='session/prompt'){
        assert.equal(ready,true);
        assert.equal(request.params.sessionId,nativeId);
        assert.equal(request.params.prompt.length,1);
        assert.equal(request.params.prompt[0].text,'Run the isolated management input fixture.');
        await exercise();
        reply(request.id,{stopReason:'end_turn'});
      }else if(request.id!==undefined){
        send({jsonrpc:'2.0',id:request.id,error:{code:-32601,message:'Unsupported fixture request'}});
      }
    }catch(error){
      // Do not emit capability-bearing request data or MCP environment.
      evidence('management-input-error.txt',String(error.message).slice(0,1200));
      if(request.id!==undefined)send({jsonrpc:'2.0',id:request.id,error:{code:-32000,message:'Isolated fixture failed'}});
    }
  }
  const lines=readline.createInterface({input:process.stdin});
  let chain=Promise.resolve();
  lines.on('line',line=>{chain=chain.then(()=>receive(JSON.parse(line)));});
  lines.on('close',()=>{if(bridge)bridge.stdin.end();});
  process.on('exit',()=>{if(bridge&&!bridge.killed)bridge.kill();});
}else{
  process.exitCode=2;
}
