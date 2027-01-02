'use strict';
const $ = id => document.getElementById(id);
const content = $('content');
const pages = {overview:'總覽',accounts:'帳號與裝置',history:'監控告警',backups:'備份管理',database:'資料庫管理',settings:'伺服器設定',security:'安全與稽核',external:'外部應用'};
let page = 'overview', account = null, generation = 0, authenticated = false, loading = false;
let installPrompt = null;

function el(tag, text, cls) {
  const node = document.createElement(tag);
  if (text !== undefined) node.textContent = String(text);
  if (cls) node.className = cls;
  return node;
}
function note(text, error = false) {
  $('notice').textContent = text;
  $('notice').dataset.error = String(error);
}
function showLogin(text = '') {
  generation++;
  authenticated = false;
  loading = false;
  account = null;
  content.replaceChildren();
  $('updated').textContent = '';
  $('app').hidden = true;
  $('logout').hidden = true;
  $('operator-key').value = '';
  $('login-panel').hidden = false;
  note(text, Boolean(text));
}
function showApp() {
  authenticated = true;
  $('login-panel').hidden = true;
  $('app').hidden = false;
  $('logout').hidden = false;
}
class HttpError extends Error {
  constructor(status) { super('HTTP ' + status); this.status = status; }
}
async function api(path, body) {
  const options = {
    method:body === undefined ? 'GET' : 'POST',
    credentials:'same-origin', cache:'no-store',
    headers:{'X-Alera-Admin':'1'},
  };
  if (body !== undefined) {
    options.headers['Content-Type'] = 'application/json';
    options.body = JSON.stringify(body);
  }
  const response = await fetch('/api/' + path, options);
  if (!response.ok) throw new HttpError(response.status);
  return response.json();
}
function errorMessage(error) {
  if (error.status === 409) return '資料已變更、重複或不符合操作條件，請重新整理後再確認。';
  if (error.status === 429) return '操作次數過多或已有預檢進行中，請稍後再試。';
  if (error.status === 403) return '管理來源不符或請求遭拒絕。';
  if (error.status === 401) return '登入無效或工作階段已逾期。';
  if (error.status === 400) return '設定或確認內容不正確。';
  return '無法取得伺服器資料，請確認連線後重試。';
}
function panel(title) {
  const p = el('section',undefined,'panel');
  p.append(el('h2',title));
  return p;
}
function display(v) {
  if (v === null || v === undefined) return '未取得';
  if (typeof v === 'boolean') return v ? '是' : '否';
  if (typeof v === 'object') return JSON.stringify(v);
  return String(v);
}
function details(rows) {
  const box = el('div',undefined,'rows');
  for (const [key,val] of rows) {
    const row = el('div',undefined,'detail');
    row.append(el('span',key,'muted'),el('span',display(val)));
    box.append(row);
  }
  return box;
}
function rawReport(title, value) {
  const p = panel(title);
  p.append(el('pre',JSON.stringify(value ?? {},null,2)));
  return p;
}
function metrics(rows) {
  const grid = el('div',undefined,'grid');
  for (const [label,val] of rows) {
    const item = el('section',undefined,'panel metric');
    item.append(el('span',label,'muted'),el('strong',display(val)));
    grid.append(item);
  }
  return grid;
}
const formatBytes = (value, divisor=1048576, unit='MiB') => Number.isFinite(value) ? (value/divisor).toLocaleString(undefined,{maximumFractionDigits:1})+' '+unit : null;
const stamp = value => Number.isFinite(value) ? new Date(value*1000).toLocaleString() : '未取得';
function field(form,label,type='text',options={}) {
  const wrap=el('label',undefined,'field'); wrap.append(el('span',label));
  const input=el('input'); input.type=type; Object.assign(input,options); wrap.append(input); form.append(wrap); return input;
}
function actionForm(title,phrase,action,success,setup,refresh=true) {
  const form=el('form',undefined,'device-form');
  const payload=setup ? setup(form) : ()=>({});
  const confirm=field(form,'確認文字：'+phrase,'text',{required:true,autocomplete:'off'});
  const submit=el('button',title); submit.type='submit'; form.append(submit);
  const resultBox=el('div'); resultBox.setAttribute('aria-live','polite'); form.append(resultBox);
  form.addEventListener('submit',async event=>{
    event.preventDefault();
    if(confirm.value!==phrase){note('確認文字不正確。',true);return;}
    const current=generation,body=payload();
    if(body===null)return;
    submit.disabled=true; resultBox.replaceChildren(); note('正在執行…');
    try {
      const data=await api(action,{...body,confirmation:confirm.value});
      if(current!==generation||!form.isConnected||!authenticated)return;
      if(refresh)await loadPage();
      else resultBox.append(rawReport('操作結果',data));
      if(current===generation)note(success);
    }catch(error){if(current===generation){if(error.status===401)showLogin(errorMessage(error));else note(errorMessage(error),true);}}
    finally{confirm.value='';submit.disabled=false;}
  });
  return form;
}
function renderOverview(data) {
  const db = data.database || {}, live = data.liveRelay || {};
  const resources=live.serverResources||{}, transport=live.transport||{}, totals=transport.totals||{};
  const boxes = metrics([
    ['Relay 連線',data.liveWebSocketCount],
    ['服務狀態',data.healthProbe==='ok'?'正常':data.healthProbe],
    ['CPU',Number.isFinite(resources.cpuPercent?.value)?resources.cpuPercent.value+'%':null],
    ['RAM',formatBytes(resources.residentBytes?.value)],
    ['磁碟剩餘',formatBytes(resources.databaseFreeBytes?.value,1073741824,'GiB')],
    ['接收流量',formatBytes(totals.receivedBinaryBytes)],
    ['傳送流量',formatBytes(totals.sentBinaryBytes)],
    ['啟用帳號',db.activeAccounts],
    ['Runtime',db.runtimes],
    ['手機裝置',db.mobiles],
    ['待核准／停用',db.devicesAwaitingApprovalOrDisabled],
    ['設定版本',db.configurationRevisions],
    ['Bot 設定版本',db.botsConfigurationRevisions],
  ]);
  const p = panel('伺服器狀態');
  p.append(details([['資料庫',data.storage],['健康探測',data.healthProbe],['即時觀測',live.state],['Socket 上限',live.socketLimit],['已占用 Socket',live.occupiedSocketSlots],['待處理流量',formatBytes(live.chargedQueueBytes)],['登入憑證家族',db.liveLoginFamilies]]));
  return [boxes,p,rawReport('即時 Relay 與資源資料',live)];
}
function svgNode(tag, attrs = {}, label) {
  const node = document.createElementNS('http://www.w3.org/2000/svg', tag);
  for (const [key,value] of Object.entries(attrs)) node.setAttribute(key,String(value));
  if (label !== undefined) node.textContent = label;
  return node;
}
function historyChart(title, unit, samples, lines, fixedMax) {
  const box = panel(title);
  const points = samples.filter(p => Number.isFinite(p.observedAt));
  const series = lines.map(([name,key,divisor = 1],index) => ({name,index,values:points.map(p => {
    const value = key.split('.').reduce((v,k) => v?.[k],p);
    return Number.isFinite(value) && value >= 0 ? value/divisor : null;
  })}));
  const observed = series.flatMap(s => s.values.filter(v => v !== null));
  if (!observed.length) { box.append(el('p','尚無可用歷史觀測。','muted')); return box; }
  const max = fixedMax ?? Math.max(1,...observed);
  const first = points[0].observedAt, last = points.at(-1).observedAt;
  const graph = svgNode('svg',{viewBox:'0 0 640 180',role:'img','aria-label':title+' '+unit,class:'history-chart'});
  for (const y of [20,85,150]) graph.append(svgNode('line',{x1:66,x2:624,y1:y,y2:y,class:'chart-grid'}));
  graph.append(svgNode('text',{x:60,y:24,'text-anchor':'end'},max.toLocaleString(undefined,{maximumFractionDigits:1})),svgNode('text',{x:60,y:154,'text-anchor':'end'},'0'),svgNode('text',{x:66,y:173},unit));
  const legend = el('div',undefined,'chart-legend');
  for (const s of series) {
    let path = '', continuous = false;
    const dots = [];
    for (let i=0;i<points.length;i++) {
      const p=points[i], value=s.values[i];
      if (p.continuous !== true) continuous=false;
      if (value === null) { continuous=false; continue; }
      const x=first===last?345:66+558*Math.max(0,Math.min(1,(p.observedAt-first)/(last-first)));
      const y=150-130*Math.min(1,value/max);
      path+=(continuous?'L':'M')+x.toFixed(2)+','+y.toFixed(2)+' ';
      if (!continuous) dots.push(svgNode('circle',{cx:x,cy:y,r:2.7,class:'chart-dot chart-'+s.index}));
      continuous=true;
    }
    graph.append(svgNode('path',{d:path,class:'chart-line chart-'+s.index}),...dots);
    legend.append(el('span',s.name,'chart-label chart-'+s.index));
  }
  box.append(graph,legend,el('p',new Date(first*1000).toLocaleString()+' — '+new Date(last*1000).toLocaleString(),'muted'));
  return box;
}
function deviceCard(row, accountId, disabled) {
  const card = panel(row.name || row.id);
  card.append(details([['裝置 ID',row.id],['類型',{desktop:'電腦版',web:'網頁版',phone:'手機版'}[row.platform]||row.kind],['連線觀測',row.online===true?'已連線':row.online===false?'未連線':'未取得'],['有效登入工作階段',row.activeLoginFamilies],['Relay',row.relayEnabled],['MCP',row.mcpAccess],['金鑰版本',row.keyVersion],['撤銷',row.revokedAt != null]]));
  card.append(el('p','SHA-256: ' + display(row.keyFingerprintSha256),'fingerprint'));
  if (disabled || row.revokedAt != null) return card;
  card.append(actionForm('撤銷裝置（不可逆）','REVOKE DEVICE','accounts/'+encodeURIComponent(accountId)+'/device-revoke','已撤銷裝置及其授權。',()=>()=>({kind:row.kind,deviceId:row.id})));
  if (row.relayEnabled) card.append(actionForm('停用裝置','APPLY','accounts/'+encodeURIComponent(accountId)+'/policy','裝置已停用。',()=>()=>({
    kind:row.kind,deviceId:row.id,keyFingerprintSha256:row.keyFingerprintSha256,keyVersion:row.keyVersion,
    relayEnabled:row.relayEnabled,mcpAccess:row.mcpAccess,policy:'off'})));
  else if (row.keyFingerprintSha256) card.append(el('p','請在已核准的 Alera 電腦版核准此裝置。','muted'));
  return card;
}
async function renderAccounts(current) {
  const rows = await api('accounts');
  if (current !== generation) return [];
  const p = panel('帳號');
  const create=panel('新增本機帳號');
  const form=el('form',undefined,'device-form');
  const email=field(form,'登入 Email','email',{required:true,maxLength:320,autocomplete:'off'});
  const password=field(form,'初始密碼（至少 12 字元）','password',{required:true,minLength:12,maxLength:1024,autocomplete:'new-password'});
  const repeat=field(form,'確認密碼','password',{required:true,minLength:12,maxLength:1024,autocomplete:'new-password'});
  const submit=el('button','建立帳號');submit.type='submit';form.append(submit);
  form.addEventListener('submit',async event=>{
    event.preventDefault();if(password.value!==repeat.value){note('密碼不一致。',true);return;}
    const current=generation,body={email:email.value,password:password.value};password.value='';repeat.value='';submit.disabled=true;
    try{const data=await api('accounts',body);if(current===generation){account=data.accountId;await loadPage();note('帳號已建立。第一台登入的電腦會自動核准。');}}
    catch(error){if(current===generation){if(error.status===401)showLogin(errorMessage(error));else note(errorMessage(error),true);}}
    finally{submit.disabled=false;}
  });create.append(form);
  if (!rows.length) { p.append(el('p','尚無帳號。')); return [create,p]; }
  if (!rows.some(row => row.id === account)) account = rows[0].id;
  for (const row of rows) {
    const button = el('button',row.email + (row.revokedAt != null ? '（已撤銷）' : row.admin ? '（管理者）' : ''),'account');
    button.setAttribute('aria-pressed',String(row.id === account));
    button.addEventListener('click', () => { account = row.id; navigate('accounts'); });
    p.append(button);
  }
  const selected = rows.find(row => row.id === account);
  const actions=panel('帳號操作：'+selected.email);
  if(selected.revokedAt!=null)actions.append(el('p','帳號已撤銷，不能登入。'));
  else {
    if(selected.localLogin) actions.append(actionForm('重設密碼','RESET','accounts/'+encodeURIComponent(selected.id)+'/password','密碼已重設，舊登入工作階段已撤銷。',form=>{
      const password=field(form,'新密碼（至少 12 字元）','password',{required:true,minLength:12,maxLength:1024,autocomplete:'new-password'});
      const repeat=field(form,'確認新密碼','password',{required:true,minLength:12,maxLength:1024,autocomplete:'new-password'});
      return ()=>{if(password.value!==repeat.value){note('密碼不一致。',true);return null;}const value=password.value;password.value='';repeat.value='';return {password:value};};
    }));
    else actions.append(el('p','此帳號使用外部登入，請由身分提供者重設密碼。','muted'));
    actions.append(el('p','管理者可以在 Alera 的帳號設定裡管理帳號，看不到別人的內容。','muted'),actionForm(selected.admin ? '取消管理者' : '設為管理者','CHANGE ADMIN','accounts/'+encodeURIComponent(selected.id)+'/admin','已變更管理者身分。',()=>()=>({admin:!selected.admin})));
    actions.append(el('p','停用為永久撤銷，將使帳號、裝置與登入授權失效。','muted'),actionForm('停用帳號（不可逆）','REVOKE ACCOUNT','accounts/'+encodeURIComponent(selected.id)+'/revoke','已永久撤銷帳號。'));
  }
  const devices = await api('accounts/' + encodeURIComponent(selected.id) + '/devices');
  const title = el('h2','已註冊裝置');
  if (selected.revokedAt == null && devices.some(d => d.revokedAt == null)) actions.append(
    el('p','沒有電腦能核准裝置時使用。所有裝置會立即失去連線權限，下一台連線的電腦自動核准，其他裝置再由該電腦核准。','muted'),
    actionForm('重設裝置核准','RESET DEVICES','accounts/'+encodeURIComponent(selected.id)+'/devices','裝置核准已重設，請先連線要使用的電腦。'));
  return [create,p,actions,title,...(devices.length ? devices.map(d => deviceCard(d,selected.id,selected.revokedAt != null)) : [el('p','尚無裝置。')])];
}
function renderHistory(data) {
  const history = data.history || {};
  const samples = Array.isArray(history.samples) ? history.samples : [];
  const p = panel('歷史與告警');
  p.append(details([['觀測狀態',history.state],['歷史樣本',history.samples?.length ?? 0],['最後採樣',history.lastSampleAt ? new Date(history.lastSampleAt*1000).toLocaleString() : null]]));
  const configure=el('button','調整告警門檻','secondary');configure.type='button';configure.addEventListener('click',()=>navigate('settings'));p.append(configure);
  const charts = el('div',undefined,'charts');
  for (const args of [
    ['連線數','連線',[['Runtime','runtimes'],['手機','mobiles'],['就緒手機','readyMobiles']]],
    ['容量使用率','%',[['Socket','socketPercent'],['Queue','queuePercent']],100],
    ['Relay 流量','KiB/s',[['接收','interval.receivedBytesPerSecond',1024],['傳送','interval.sentBytesPerSecond',1024]]],
    ['連線與續期失敗','次／分鐘',[['拒絕','interval.rejectedPerMinute'],['寫入失敗','interval.writeFailuresPerMinute'],['續期失敗','interval.renewalFailuresPerMinute']]],
    ['CPU','%',[['CPU','resources.cpuPercent']]],
    ['記憶體','MiB',[['RAM','resources.residentBytes',1048576]]],
    ['儲存剩餘容量','GiB',[['資料庫','resources.databaseFreeBytes',1073741824],['備份','resources.backupFreeBytes',1073741824],['診斷','resources.diagnosticsFreeBytes',1073741824]]],
    ['連續備份失敗','次',[['失敗','backupScheduler.consecutiveFailures']]],
  ]) charts.append(historyChart(args[0],args[1],samples,args[2],args[3]));
  return [p,charts,rawReport('告警狀態',history.alerts),rawReport('最近 20 筆告警事件',(history.alertEvents || []).slice(0,20)),rawReport('資源與備份', {resources:data.resources,backups:data.backups})];
}
const driverName = driver => ({sqlite:'SQLite',postgres:'PostgreSQL'})[driver] || '未知';
const databaseStates = {ready:'來源結構正確',empty:'目標已初始化且無資料',notEmpty:'目標含資料，不可直接遷移',notConfigured:'尚未設定目標',notChecked:'來源異常，未檢查目標',timeout:'連線或查詢逾時',unavailableOrInvalidSchema:'無法連線或結構版本不符'};
const migrationTables = {accounts:'帳號',account_identities:'OAuth 身分',local_credentials:'本機登入憑證',relay_devices:'裝置及權限',configuration_revisions:'設定版本',bots_configuration_revisions:'Bot 設定版本',configuration_request_limits:'設定請求限額',account_admin_audit:'帳號管理紀錄',auth_transactions:'登入交易',refresh_token_families:'更新憑證家族',refresh_tokens:'更新憑證',mobile_enrollments:'手機配對碼',relay_issued_grants:'Relay 授權',relay_used_grants:'已使用授權'};
function inventoryRows(values) {
  return Object.entries(values || {}).map(([key,count]) => [migrationTables[key] || key,count]);
}
function migrationReport(data) {
  const result = panel(data.preflightPassed ? '唯讀預檢通過' : '尚未符合遷移條件');
  result.append(details([['來源',driverName(data.sourceDriver)],['目標',driverName(data.targetDriver)],['來源檢查',databaseStates[data.sourceState] || '未取得'],['目標檢查',databaseStates[data.targetState] || '未取得'],['預檢時間',new Date(data.observedAt*1000).toLocaleString()]]));
  result.append(el('p','這是唯讀快照，不是實際資料寫入演練，也不會變更目前使用的資料庫。正式停機後須重新驗證。','muted'));
  if (data.sourceInventory) {
    result.append(el('h3','預計遷移的資料'),details(inventoryRows(data.sourceInventory.rows)),el('h3','遷移時不保留的登入／暫時授權'),details(inventoryRows(data.sourceInventory.discarded)));
    result.append(el('p','切換後裝置必須重新登入，既有暫時授權不可重用。','muted'));
  }
  return result;
}
function renderMaintenance(data, database, backups) {
  const p=panel('離線維護任務');
  p.append(el('p','網頁僅提交或取消任務。本機管理員停止兩個服務、完成必要備份後，使用受限 CLI 執行。停機期間以 CLI 查詢進度；重啟後此頁讀取持久化結果。','muted'));
  if(!data.enabled){p.append(el('p','尚未啟用離線維護鎖。'));return p;}
  const supervisor=data.supervisor;
  if(supervisor?.state){
    const phases={starting:'啟動中',running:'服務運行中',stopping:'停止中',executing:'執行維護中',held:'維護完成，保持停機',stopped:'已停止',needsReview:'須人工核對'};
    p.append(details([['原生服務監督器',phases[supervisor.state.phase]||supervisor.state.phase],['監督器世代',supervisor.state.generation],['最後心跳',stamp(supervisor.state.heartbeat)],['等待操作',supervisor.requestPending]]));
    if(supervisor.activeProfile)p.append(details([['已保存啟用資料庫',driverName(supervisor.activeProfile.driver)],['切換任務 ID',supervisor.activeProfile.jobId],['新服務健康驗證',supervisor.running?'已通過':'尚未確認']]));
    if(supervisor.recovery?.available){
      p.append(details([['切換開放狀態',supervisor.recovery.phase==='exposed'?'已進入啟動階段，不可直接回滾':'尚未開放或等待復原'],['上一個資料庫',driverName(supervisor.recovery.previousProfile?.driver)],['未開放前回滾資格',supervisor.recovery.rollbackAllowed?'可於離線核對後執行':'不可直接回滾']]));
    }
    if(supervisor.running&&!supervisor.requestPending){
      p.append(el('p','重新啟動會中斷現有連線，並使管理員需要重新登入；不會切換資料庫。','muted'));
      p.append(actionForm('重新啟動 Relay 與 Web Admin','RESTART','maintenance/restart','重啟請求已接受；服務恢復後請重新登入。',()=>()=>({generation:supervisor.state.generation}),false));
    }
  }
  const job=data.job;
  const stages={queued:'等待離線執行',backingUp:'備份來源',dryRun:'交易預演',migrating:'正式遷移',restoring:'還原候選檔',prepared:'資料已備妥，尚未切換',cancelled:'已取消',needsReview:'執行異常，須人工核對',reviewed:'已人工核對'};
  if(job){
    p.append(details([['任務 ID',job.id],['類型',job.request?.kind==='restore'?driverName(job.sourceDriver)+' 還原':'資料庫遷移'],['來源',driverName(job.sourceDriver)],['目標',driverName(job.targetDriver)],['階段',stages[job.stage]||job.stage],['建立時間',stamp(job.createdAt)],['更新時間',stamp(job.updatedAt)],['來源獨立備份',job.sourceBackupCreated]]));
    if(job.needsReview)p.append(el('p','任務可能已中斷或提交結果不明，禁止直接重試。須在離線狀態人工核對兩端資料庫，再使用 maintenance-review。','muted'));
    if(job.report)p.append(rawReport('任務報告',job.report));
    if(job.stage==='queued'){
      p.append(el('p','離線且已備份後，於本機執行下列命令。此命令不會停止或重啟服務。','muted'),el('pre','alera-cloud private maintenance-run '+job.id+' confirm-offline-backed-up'));
      if(supervisor?.running&&!supervisor.requestPending)p.append(el('p','若由原生監督器管理，完成必要外部備份後可於本機授權自動停機與執行；完成後兩個服務維持停機。','muted'),el('pre','alera-cloud private supervisor-maintain '+supervisor.state.generation+' '+job.id+' confirm-offline-backed-up'));
      if(supervisor?.running&&supervisor.automaticCutover&&!supervisor.requestPending)p.append(el('p','亦可由本機授權完整切換：停止服務、遷移或還原、驗證目的庫、保存新設定並重新啟動。切換後異常會保持待核對，不會自動切回舊庫。','muted'),el('pre','alera-cloud private supervisor-switch '+supervisor.state.generation+' '+job.id+' confirm-cutover-backed-up'));
      p.append(actionForm('取消等待中的任務','CANCEL','maintenance/cancel','已取消維護任務。',()=>()=>({jobId:job.id})));
    }
    if(job.stage==='prepared')p.append(el('p',supervisor?.activeProfile?.jobId===job.id?(supervisor.running?'新資料庫設定已啟用，服務健康驗證通過。':'新資料庫設定已保存，尚未確認服務健康；需要人工核對。'):'備妥不等於切換完成。保持原服務停機，人工確認目標及部署配置後再切換；若已重新開放舊資料庫寫入，必須重新核對差異。','muted'));
  } else p.append(el('p','目前沒有維護任務。'));
  if(!job||['prepared','cancelled','reviewed'].includes(job.stage)){
    if(database.targetConfigured)p.append(actionForm('提出離線遷移任務','QUEUE OFFLINE','maintenance','已建立等待離線執行的任務。',()=>()=>({request:{kind:'migrate'},expectedJobId:job?.id??null})));
    const snapshots=[...(backups?.manual||[]),...(backups?.scheduled?.snapshots||[])];
    if((database.currentDriver==='sqlite'||database.postgresRestoreTargetConfigured)&&snapshots.length){
      if(database.currentDriver==='postgres')p.append(el('p','PostgreSQL 還原必須由本機管理員預先建立不同名稱的全新空白資料庫，並隔離所有外部連線。離線維護會再次檢查，還原後撤銷暫時授權及裝置權限。','muted'));
      p.append(actionForm('提出離線還原任務','QUEUE OFFLINE','maintenance','已建立等待離線還原的任務。',form=>{
        const label=el('label',undefined,'field');label.append(el('span','選擇已存在的備份'));
        const select=el('select');select.required=true;
        for(const row of snapshots){const option=el('option',row.id+' · '+stamp(row.createdAt));option.value=row.id;select.append(option);}
        label.append(select);form.append(label);
        return ()=>({request:{kind:'restore',backupId:select.value},expectedJobId:job?.id??null});
      }));
    }
  }
  const history=data.history;
  if(history){
    p.append(el('h3','歷史維護任務'),el('p','保存 '+(history.entries||[]).length+' / '+history.limit+' 筆已結束任務；達上限須由本機管理員封存，不會自動刪除。','muted'));
    for(const old of history.entries||[]){
      const item=el('details');item.append(el('summary',stamp(old.updatedAt)+' · '+driverName(old.sourceDriver)+' → '+driverName(old.targetDriver)+' · '+(stages[old.stage]||old.stage)));
      item.append(details([['任務 ID',old.id],['類型',old.request?.kind==='restore'?driverName(old.sourceDriver)+' 還原':'資料庫遷移'],['建立時間',stamp(old.createdAt)],['結果',stages[old.stage]||old.stage]]));
      if(old.report)item.append(rawReport('歷史報告',old.report));p.append(item);
    }
  }
  return p;
}
function renderDatabase(data) {
  const p = panel('資料庫類型與切換預檢');
  p.append(details([['目前管理資料庫',driverName(data.currentDriver)],['目的資料庫',data.targetConfigured?'已由伺服器設定':'尚未設定'],['離線維護鎖',data.maintenanceFenceEnabled?'已啟用（共用程序鎖）':'未啟用'],['切換方式','停機遷移後重新啟動']]));
  p.append(el('p','目前類型指此管理程序實際使用的資料庫，不代表已驗證 Relay 程序也使用同一位置。','muted'));
  const form = el('form',undefined,'device-form');
  const label = el('label','目的資料庫類型'); label.htmlFor='migration-target';
  const select = el('select'); select.id='migration-target';
  for (const driver of ['sqlite','postgres']) {
    const option = el('option',driverName(driver)+(driver===data.currentDriver?'（目前）':''));
    option.value=driver; option.disabled=driver===data.currentDriver; select.append(option);
  }
  select.value=data.targetDriver;
  const submit = el('button','執行唯讀預檢'); submit.type='submit';
  const report = el('div'); report.setAttribute('aria-live','polite');
  form.append(label,select,submit);
  form.addEventListener('submit',async event => {
    event.preventDefault();
    const current=generation;
    submit.disabled=true; select.disabled=true; report.replaceChildren();
    note('正在檢查來源與目的資料庫…');
    try {
      const value=await api('database/preflight',{targetDriver:select.value});
      if(current!==generation || !p.isConnected || !authenticated) return;
      report.replaceChildren(migrationReport(value));
      note(value.preflightPassed?'預檢通過；請依停機遷移流程操作。':'預檢未通過，未修改任何資料。',!value.preflightPassed);
    } catch(error) {
      if(current!==generation || !p.isConnected) return;
      if(error.status===401) showLogin(errorMessage(error)); else note(errorMessage(error),true);
    } finally { submit.disabled=false; select.disabled=false; }
  });
  p.append(form);
  const plan=panel('安全切換與失敗回復');
  const steps=el('ol',undefined,'migration-steps');
  for(const instruction of [
    '由本機管理員設定獨立且已初始化的空白目的資料庫；連線密碼及路徑不經過網頁。',
    '執行此頁唯讀預檢，確認來源版本、目標版本及目標是否空白。',
    '停止 Relay、Web Admin 及其他寫入程序，備份來源資料庫與部署設定。',
    '以原有離線遷移工具先執行 dry-run，再明確確認正式遷移。任何資料寫入或核對失敗均須中止。',
    '將兩個服務設定到同一個新資料庫，重新啟動並驗證登入、裝置權限、設定同步與 Relay。',
    '切換失敗且目標尚無新業務資料時，停止新服務並復原舊部署設定。若目標已接受新寫入，需先備份並人工處理差異，不能直接切回。',
  ]) steps.append(el('li',instruction));
  plan.append(steps,el('p','正式遷移及服務重啟仍須本機管理員執行；SQLite 備份及還原候選檔可在備份頁操作。','muted'));
  return [p,report,plan];
}
const settingLabels={
  ALERA_PRIVATE_TCP_LIMIT:'TCP 連線上限',
  ALERA_PRIVATE_SOCKET_LIMIT:'Relay WebSocket 上限',
  ALERA_PRIVATE_IDLE_SECONDS:'WebSocket 閒置逾時（秒）',
  ALERA_PRIVATE_ACCESS_TOKEN_SECONDS:'Access Token 有效期限（秒）',
  ALERA_PRIVATE_HISTORY_SAMPLES:'歷史保留樣本數（0 或 4–1440）',
  ALERA_PRIVATE_ALERT_SOCKET_PERCENT:'Socket 使用率告警（%）',
  ALERA_PRIVATE_ALERT_QUEUE_PERCENT:'佇列使用率告警（%）',
  ALERA_PRIVATE_ALERT_REJECTED_PER_MINUTE:'拒絕連線告警（次／分鐘）',
  ALERA_PRIVATE_ALERT_WRITE_FAILURES_PER_MINUTE:'寫入失敗告警（次／分鐘）',
  ALERA_PRIVATE_ALERT_RENEWAL_FAILURES_PER_MINUTE:'續期失敗告警（次／分鐘）',
  ALERA_PRIVATE_ALERT_CPU_PERCENT:'CPU 告警（%）',
  ALERA_PRIVATE_ALERT_RESIDENT_MIB:'RAM 告警（MiB）',
  ALERA_PRIVATE_ALERT_DISK_FREE_MIB:'磁碟剩餘告警（MiB）',
  ALERA_SQLITE_BACKUP_ENABLED:'定期備份（0 停用／1 啟用，須已設定備份目錄）',
  ALERA_SQLITE_BACKUP_INTERVAL_HOURS:'SQLite 備份週期（小時）',
  ALERA_SQLITE_BACKUP_MAX_AGE_DAYS:'備份最大保留天數',
  ALERA_SQLITE_BACKUP_KEEP:'備份保留份數',
  ALERA_SQLITE_BACKUP_MAX_MIB:'備份總容量上限（MiB）',
  ALERA_POSTGRES_BACKUP_ENABLED:'PostgreSQL 定期備份（0 停用／1 啟用）',
  ALERA_POSTGRES_BACKUP_INTERVAL_HOURS:'PostgreSQL 備份週期（小時）',
  ALERA_POSTGRES_BACKUP_MAX_AGE_DAYS:'PostgreSQL 最大保留天數',
  ALERA_POSTGRES_BACKUP_KEEP:'PostgreSQL 備份保留份數',
  ALERA_POSTGRES_BACKUP_MAX_MIB:'PostgreSQL 備份總容量上限（MiB）',
};
function renderSettings(data) {
  const p=panel('伺服器設定');
  p.append(el('p','設定儲存於伺服器端。Relay 與 Web Admin 必須使用相同受保護設定目錄並重新啟動，才會讀取新值；不是即時熱更新。','muted'));
  p.append(details([['設定狀態',data.editable?'可編輯':'未設定管理狀態目錄'],['待重新載入',data.pendingRestart],['目前作用範圍','Web Admin 程序的啟動設定']]));
  if(!data.editable){p.append(details(Object.entries(data.values||{}).map(([key,value])=>[settingLabels[key]||key,value])));return [p];}
  p.append(actionForm('儲存設定','SAVE','settings','設定已保存，請依部署流程重新啟動 Relay 與 Web Admin。',form=>{
    const fields=[];
    for(const [title,filter] of [
      ['連線與 Token',key=>/^ALERA_PRIVATE_(TCP_LIMIT|SOCKET_LIMIT|IDLE_SECONDS|ACCESS_TOKEN_SECONDS)$/.test(key)],
      ['監控與告警',key=>key.startsWith('ALERA_PRIVATE_HISTORY')||key.startsWith('ALERA_PRIVATE_ALERT')],
      ['SQLite 排程及保留策略',key=>key.startsWith('ALERA_SQLITE_BACKUP')],
      ['PostgreSQL 排程及保留策略',key=>key.startsWith('ALERA_POSTGRES_BACKUP')],
    ]){
      form.append(el('h3',title));
      for(const spec of (data.specs||[]).filter(s=>filter(s.key))){
        const input=field(form,settingLabels[spec.key]||spec.key,'number',{min:spec.min,max:spec.max,step:1,required:true,value:data.values[spec.key]});
        fields.push([spec.key,input]);
        form.append(el('small','啟動值：'+display(data.activeValues?.[spec.key])+'；範圍 '+spec.min+'–'+spec.max,'muted'));
      }
    }
    return ()=>{
      const values=Object.fromEntries(fields.map(([key,input])=>[key,Number(input.value)]));
      if(Object.values(values).some(v=>!Number.isSafeInteger(v))||values.ALERA_PRIVATE_SOCKET_LIMIT>values.ALERA_PRIVATE_TCP_LIMIT){note('數值不符合範圍。',true);return null;}
      return {expectedRevision:data.revision??null,values};
    };
  }));
  return [p];
}
function renderBackups(data) {
  const schedule=data.scheduled||{};
  const postgres=data.driver==='postgres';
  const p=panel((postgres?'PostgreSQL':'SQLite')+' 備份與排程');
  p.append(details([['定期備份',schedule.configured?(schedule.enabled===false?'停用':'已設定'):'未設定'],['備份數',schedule.completedCount],['總大小',formatBytes(schedule.completedBytes)],['最後備份',stamp(schedule.latestCompletedAt)],['間隔（秒）',schedule.intervalSeconds],['保留份數',schedule.keep],['保留天數',Number.isFinite(schedule.maxAgeSeconds)?schedule.maxAgeSeconds/86400:null],['容量上限',formatBytes(schedule.maxBytes)]]));
  if(postgres)p.append(details([['原生備份工具',schedule.clientReady?'已配置':'未配置']]),el('p','封存 alera_private schema；完成時檢查 SHA-256 及 pg_restore 完整解碼。此檢查不等同於已在新資料庫實際還原。封存檔包含敏感資料，必須離線受保護保存。','muted'));
  const configure=el('button','調整排程與保留策略','secondary');configure.type='button';configure.addEventListener('click',()=>navigate('settings'));p.append(configure);
  const manual=panel('手動備份');
  manual.append(el('p',postgres?'手動與排程 PostgreSQL 封存共用保留份數、天數與容量政策；需要長期保存時，請本機另行封存。網頁不支援 PostgreSQL 直接還原。':'手動備份與排程保留區分開管理。備份及還原皆執行完整性驗證；還原產生新的候選檔，現用資料庫不變。','muted'));
  if(data.manualEnabled)manual.append(actionForm('立即備份','BACKUP','backups/action','已建立驗證通過的手動備份。',()=>()=>({action:'create'})));
  else manual.append(el('p',postgres?'須配置受保護的 PostgreSQL 備份目錄、原生備份工具及管理狀態目錄。':'須設定受保護的管理狀態目錄，並使用 SQLite。'));
  const items=[...(data.manual||[]),...(schedule.snapshots||[])];
  const cards=items.map(row=>{
    const card=panel(row.manual||row.id?.startsWith('manual:')?'手動備份':'排程備份');
    card.append(details([['識別碼',row.id],['時間',stamp(row.createdAt)],['大小',formatBytes(row.bytes)]]));
    if(data.manualEnabled){
      card.append(actionForm('驗證備份','VERIFY','backups/action','備份完整性驗證通過。',()=>()=>({action:'verify',id:row.id}),false));
      if(!postgres){
        card.append(actionForm('還原至新候選檔','RESTORE NEW','backups/action','已建立還原候選檔，尚未切換資料庫。',()=>()=>({action:'restore',id:row.id}),false));
        card.append(el('p','還原候選檔需在停機後由本機管理員指定為新資料庫。舊登入憑證及裝置權限不會恢復，必須重新登入並重設裝置核准。','muted'));
      }
    }
    return card;
  });
  return [p,manual,el('h2','備份清單'),...(cards.length?cards:[el('p','尚無備份。')])];
}
const auditActions={login:'管理員登入',logout:'登出',account_create:'新增帳號',password_reset:'密碼重設',account_revoke:'帳號停用',account_admin:'管理者身分',device_policy:'停用裝置',device_revoke:'撤銷裝置',device_reset:'重設裝置核准',settings_save:'儲存設定',backup_action:'備份操作',database_preflight:'資料庫預檢',maintenance_queue:'提交維護任務',maintenance_cancel:'取消維護任務',supervisor_restart:'請求服務重啟',oauth_client_create:'新增外部應用',oauth_client_revoke:'停用外部應用',oauth_grant_revoke:'撤銷外部授權'};
function renderSecurity(data) {
  const p=panel('管理員安全');
  p.append(details([['身分','獨立管理員金鑰'],['工作階段','30 分鐘'],['稽核儲存',data.persistent?'持久化檔案':'程序記憶體（重啟消失）'],['近期事件上限',data.recentLimit]]));
  p.append(el('p','管理員金鑰不與一般帳號共用；登入、登出與管理操作只記錄事件及結果，不記錄密碼、Cookie、金鑰或資料庫連線資訊。','muted'));
  const list=panel('操作稽核紀錄');
  const entries=(data.entries||[]).slice().reverse();
  if(!entries.length)list.append(el('p','目前沒有紀錄。'));
  for(const event of entries){
    const row=el('div',undefined,'audit-row');
    row.append(el('strong',auditActions[event.action]||event.action),details([['時間',stamp(event.at)],['階段',event.phase==='result'?'結果':'操作開始'],['結果',event.status==null?'尚未確認':event.status>=200&&event.status<300?'成功':'HTTP '+event.status],['帳號 ID',event.account],['事件 ID',event.id]]));list.append(row);
  }
  return [p,list];
}
async function renderExternal(current) {
  const [clients,accounts] = await Promise.all([api('oauth-clients'),api('accounts')]);
  if (current !== generation) return [];
  const create=panel('新增外部應用');
  create.append(el('p','僅在伺服器開啟外部授權時可使用。回呼網址須與應用提供的完全相同。','muted'));
  const form=el('form',undefined,'device-form');
  const name=field(form,'名稱','text',{required:true,maxLength:80,autocomplete:'off'});
  const redirect=field(form,'回呼網址（多個以空格分隔）','text',{required:true,maxLength:2600,autocomplete:'off'});
  const submit=el('button','建立應用');submit.type='submit';form.append(submit);
  const created=el('div');created.setAttribute('aria-live','polite');form.append(created);
  form.addEventListener('submit',async event=>{
    event.preventDefault();submit.disabled=true;created.replaceChildren();
    const current=generation;
    try{
      const data=await api('oauth-clients',{name:name.value.trim(),redirectUris:redirect.value.split(/\s+/).filter(Boolean)});
      if(current===generation){created.append(details([['Client ID',data.clientId],['Client secret（只顯示這一次）',data.clientSecret]]));note('應用已建立，請立即保存 secret。');}
    }catch(error){if(current===generation){if(error.status===401)showLogin(errorMessage(error));else note(errorMessage(error),true);}}
    finally{submit.disabled=false;}
  });create.append(form);
  const cards=clients.map(client=>{
    const card=panel(client.name);
    card.append(details([['Client ID',client.clientId],['回呼網址',client.redirectUris.join(' ')],['建立時間',stamp(client.createdAt)],['已停用',client.revokedAt != null]]));
    if(client.revokedAt==null)card.append(actionForm('停用應用（不可逆）','REVOKE CLIENT','oauth-clients/'+encodeURIComponent(client.clientId)+'/revoke','已停用應用及其全部授權。'));
    return card;
  });
  const grants=[el('h2','有效授權')];
  for(const row of accounts){
    const rows=await api('accounts/'+encodeURIComponent(row.id)+'/grants');
    if (current !== generation) return [];
    for(const grant of rows){
      const card=panel(row.email+'：'+grant.clientName);
      card.append(details([['電腦 ID',grant.runtimeId],['權限',grant.write?'讀寫':'唯讀'],['授權時間',stamp(grant.createdAt)],['上次更新',stamp(grant.lastUsedAt)]]));
      card.append(actionForm('撤銷授權','REVOKE ACCESS','oauth-grants/'+encodeURIComponent(grant.grantId)+'/revoke','已撤銷授權。'));
      grants.push(card);
    }
  }
  if(grants.length===1)grants.push(el('p','目前沒有授權。'));
  return [create,...cards,...grants];
}
async function loadPage({silent = false} = {}) {
  if (!authenticated || loading) return;
  loading = true;
  const current = generation, selectedPage = page;
  if (!silent) note('載入中…');
  try {
    let nodes;
    if (selectedPage === 'overview') nodes = renderOverview(await api('status'));
    else if (selectedPage === 'accounts') nodes = await renderAccounts(current);
    else if (selectedPage === 'external') nodes = await renderExternal(current);
    else if (selectedPage === 'history') nodes = renderHistory(await api('history'));
    else if (selectedPage === 'backups') nodes = renderBackups(await api('backups'));
    else if (selectedPage === 'security') nodes = renderSecurity(await api('audit'));
    else if (selectedPage === 'database') {
      const [database,maintenance]=await Promise.all([api('database'),api('maintenance')]);
      const backups=maintenance.enabled&&(database.currentDriver==='sqlite'||database.postgresRestoreTargetConfigured)?await api('backups'):null;
      nodes=[...renderDatabase(database),renderMaintenance(maintenance,database,backups)];
    }
    else nodes = renderSettings(await api('settings'));
    if (current !== generation || !authenticated) return;
    content.replaceChildren(...nodes);
    $('updated').textContent = '更新時間：' + new Date().toLocaleTimeString();
    note('');
  } catch (error) {
    if (current !== generation) return;
    if (error.status === 401) showLogin(errorMessage(error));
    else { content.replaceChildren(); note(errorMessage(error),true); }
  } finally { if (current === generation) loading = false; }
}
function selectPage(next) {
  page = next;
  $('page-title').textContent = pages[page];
  for (const button of $('nav').querySelectorAll('button')) {
    if (button.dataset.page === page) button.setAttribute('aria-current','page');
    else button.removeAttribute('aria-current');
  }
}
function navigate(next) {
  generation++;
  loading = false;
  content.replaceChildren();
  selectPage(next);
  void loadPage();
}
$('nav').addEventListener('click', event => {
  const button = event.target.closest('button[data-page]');
  if (button) navigate(button.dataset.page);
});
$('refresh').addEventListener('click', () => void loadPage());
$('login-form').addEventListener('submit',async event => {
  event.preventDefault();
  const input = $('operator-key'), key = input.value;
  input.value = '';
  const button = event.target.querySelector('button');
  button.disabled = true;
  const current = generation;
  try { await api('login',{key}); if (current === generation) { showApp(); navigate('overview'); } }
  catch(error) { if (current === generation) showLogin(errorMessage(error)); }
  finally { button.disabled = false; }
});
$('logout').addEventListener('click', async () => {
  try { await api('logout',{}); showLogin(); }
  catch(error) { showLogin(error.status === 401 ? '' : '未能確認伺服器登出，請連線後重新登出或等待工作階段逾期。'); }
});
async function restore() {
  const current = ++generation;
  try {
    const data = await api('status');
    if (current !== generation) return;
    showApp(); loading = false; selectPage('overview');
    content.replaceChildren(...renderOverview(data));
    $('updated').textContent = '更新時間：' + new Date().toLocaleTimeString();
  } catch(error) { if (current === generation) showLogin(error.status === 401 ? '' : errorMessage(error)); }
}
window.addEventListener('offline',() => showLogin('目前離線，管理資訊已清除。'));
window.addEventListener('online',() => void restore());
window.addEventListener('pagehide',() => { generation++; authenticated = false; content.replaceChildren(); });
window.addEventListener('pageshow',event => { if (event.persisted) void restore(); });
setInterval(() => {
  if (authenticated && !document.hidden && ['overview','history'].includes(page)) void loadPage({silent:true});
},10000);
window.addEventListener('beforeinstallprompt', event => {
  event.preventDefault(); installPrompt = event; $('install').hidden = false;
});
$('install').addEventListener('click',async () => {
  if (installPrompt) { await installPrompt.prompt(); installPrompt = null; $('install').hidden = true; }
});
window.addEventListener('appinstalled',() => { installPrompt = null; $('install').hidden = true; });
if ('serviceWorker' in navigator && window.isSecureContext) {
  navigator.serviceWorker.register('/sw.js').catch(() => {});
}
void restore();
