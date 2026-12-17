// Run already compiled Rust test executables and the production Dart client
// against a private, ephemeral SQLite cloud. No real account, daemon or keyring.
import { spawn } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as sleep } from 'node:timers/promises';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const [cloudExe, hostExe, flutterBin = process.platform === 'win32' ? 'flutter.bat' : 'flutter', seconds = '0'] = process.argv.slice(2);
if (!cloudExe || !hostExe || !/^\d+$/.test(seconds) || +seconds > 130) {
  console.error('Usage: node tool/testing/private_relay_integration.mjs <cloud-test-exe> <host-test-exe> [flutter] [renewal-seconds=0]');
  process.exit(2);
}
const dir = mkdtempSync(join(tmpdir(), 'alera-private-relay-'));
const env = { ...process.env, ALERA_PRIVATE_RELAY_FIXTURE_DIR: dir, ALERA_PRIVATE_RELAY_FIXTURE_RUNTIME_ID: randomUUID(), ALERA_PRIVATE_RELAY_RENEWAL_SECONDS: seconds };
for (const key of Object.keys(env)) {
  if (['ALERA_CLOUD_URL','ALERA_CLOUD_ISSUER','ALERA_RELAY_RENEWAL_ENABLED'].includes(key.toUpperCase())) delete env[key];
}
const children = [];
let cancelled = false;
function start(name, program, args, cwd, extra = {}) {
  console.log('Starting ' + name);
  const child = spawn(program, args, { cwd, env, stdio: ['ignore','inherit','inherit'], windowsHide: true, ...extra });
  const task = { name, child, done: false, code: null, error: null };
  task.promise = new Promise(resolve => {
    child.once('error', error => { task.error = error; task.done = true; resolve(task); });
    child.once('exit', (code, signal) => { task.code = code; task.signal = signal; task.done = true; resolve(task); });
  });
  children.push(task);
  return task;
}
function check() {
  if (cancelled) throw Error('Fixture cancelled');
  for (const task of children) if (task.done && (task.error || task.code !== 0)) {
    throw Error(task.name + ' failed (exit ' + task.code + ')');
  }
}
async function marker(name, timeout) {
  const deadline = Date.now() + timeout;
  while (!existsSync(join(dir, name))) {
    check();
    if (Date.now() >= deadline) throw Error('Timed out waiting for ' + name);
    await sleep(100);
  }
  return JSON.parse(readFileSync(join(dir, name), 'utf8'));
}
const stop = () => { cancelled = true; };
process.once('SIGINT', stop);
process.once('SIGTERM', stop);
try {
  // Windows batch executables need cmd.exe; fixed test arguments and a
  // conservatively validated executable path are the only shell inputs.
  const args = ['test','--no-pub','--reporter','expanded','test/private_cloud_interop_test.dart'];
  if (process.platform === 'win32' && /\.bat$/i.test(flutterBin)) {
    if (/[&|<>^%!\r\n"]/.test(flutterBin)) throw Error('Unsupported Flutter executable path');
    start('Flutter mobile', process.env.ComSpec || 'cmd.exe', ['/d','/s','/c','"' + '"' + flutterBin + '" ' + args.join(' ') + '"'], join(root,'mobile'), { windowsVerbatimArguments: true });
  } else {
    start('Flutter mobile', flutterBin, args, join(root,'mobile'));
  }
  // Do not spend enrollment/lease deadlines compiling the Flutter suite.
  // The ready marker is emitted inside the running test, after compilation.
  await marker('mobile-ready.json', 240000);
  start('SQLite cloud', resolve(cloudExe), ['private_cloud_server_interop_fixture','--ignored','--nocapture'], join(root,'cloud'));
  await marker('cloud.json', 15000);
  start('Runtime Host', resolve(hostExe), ['private_cloud_host_interop_fixture','--ignored','--nocapture'], join(root,'rust'));
  // Only the mobile test consumes the enrollment file. The runner must
  // not race the phone deleting its one-use enrollment after redemption.
  const mobile = await marker('mobile-done.json', 290000);
  const host = await marker('host-done.json', 20000);
  const deadline = Date.now() + 20000;
  while (children.some(c=>!c.done)) {
    check();
    if (Date.now() >= deadline) throw Error('Fixture process did not exit');
    await sleep(100);
  }
  check();
  console.log('PRIVATE_RELAY_INTEGRATION_OK ' + JSON.stringify({ ...mobile, ...host }));
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
} finally {
  for (const task of children) if (!task.done && task.child.pid) {
    if (process.platform === 'win32') {
      // Only kill this fixture-owned process tree, never an existing Host.
      await new Promise(resolve => {
        const killer = spawn('taskkill.exe',['/PID',String(task.child.pid),'/T','/F'],{stdio:'ignore',windowsHide:true});
        killer.once('error',resolve); killer.once('exit',resolve);
      });
    } else task.child.kill('SIGTERM');
  }
  // Give a terminated child a bounded opportunity to release fixture files.
  await Promise.race([Promise.all(children.map(c=>c.promise)), sleep(3000)]);
  try { rmSync(dir,{recursive:true,force:true,maxRetries:3,retryDelay:100}); } catch { console.error('Temporary fixture cleanup failed'); process.exitCode=1; }
}
