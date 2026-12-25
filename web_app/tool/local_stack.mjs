// Runs a disposable stack for the web app: private cloud, isolated Host and
// web server. No real account, project or running Alera Host is involved.
//
//   node local_stack.mjs start <alera-cloud> <alera> <new-empty-dir> [port]
//   node local_stack.mjs approve <dir>
//   node local_stack.mjs stop <dir>
//
// `alera` must be a debug build with the isolated-host-conformance feature: a
// normal Host rewrites the agent hooks in the real user profile.
import { execFileSync, spawn } from 'node:child_process';
import { randomBytes, randomUUID } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { connect } from 'node:net';
import { dirname, join, resolve } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { serveWeb } from './serve_web.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const LOGIN = 'owner@example.test';

function cloudEnvironment(config) {
  const env = { ...process.env };
  for (const key of Object.keys(env)) if (/^(ALERA_|DATABASE_)/i.test(key)) delete env[key];
  return {
    ...env,
    ALERA_DEPLOYMENT_MODE: 'private',
    DATABASE_DRIVER: 'sqlite',
    ALERA_SQLITE_PATH: join(config.dir, 'cloud', 'private.sqlite'),
    ALERA_BIND: `127.0.0.1:${config.cloudPort}`,
    ALERA_PUBLIC_BASE_URL: config.origin,
    ALERA_SIGNING_KEY_ID: 'local-web-prototype',
    ALERA_SIGNING_SEED_B64URL: config.seed,
  };
}

function cloudAdmin(config, args, input) {
  const output = execFileSync(config.cloud, ['private', ...args], {
    env: cloudEnvironment(config),
    input,
    encoding: 'utf8',
    windowsHide: true,
  });
  try {
    return JSON.parse(output);
  } catch {
    return output;
  }
}

async function until(what, probe, timeout = 30000) {
  const deadline = Date.now() + timeout;
  for (;;) {
    const value = await probe();
    if (value) return value;
    if (Date.now() > deadline) throw Error(`Timed out waiting for ${what}`);
    await sleep(200);
  }
}

function hostClient(port, token) {
  const socket = connect(port, '127.0.0.1');
  const pending = new Map();
  let buffer = '';
  let next = 1;
  socket.setEncoding('utf8');
  socket.on('data', (chunk) => {
    buffer += chunk;
    for (let end; (end = buffer.indexOf('\n')) >= 0; buffer = buffer.slice(end + 1)) {
      const message = JSON.parse(buffer.slice(0, end));
      const waiter = pending.get(message.id);
      if (!waiter) continue;
      pending.delete(message.id);
      if (message.ok) waiter.resolve(message.payload);
      else waiter.reject(Error(JSON.stringify(message.error)));
    }
  });
  const fail = (error) => {
    for (const waiter of pending.values()) waiter.reject(error ?? Error('Host closed'));
    pending.clear();
  };
  socket.on('error', fail);
  socket.on('close', () => fail());
  const call = (type, payload = {}) =>
    new Promise((resolve, reject) => {
      const id = next++;
      pending.set(id, { resolve, reject });
      socket.write(JSON.stringify({ id, type, payload }) + '\n');
    });
  return { call, socket, hello: (protocolVersion) => call('hello', { protocolVersion, token }) };
}

async function start(cloud, alera, dir, port = '8480') {
  dir = resolve(dir);
  if (existsSync(dir) && readdirSync(dir).length) throw Error(`${dir} is not empty`);
  // Without the feature the variable is ignored, and the Host would remove the
  // agent hooks from the real user profile. The name is only in such a build.
  if (!readFileSync(alera).includes('ALERA_TEST_ISOLATED_HOST')) {
    throw Error(`${alera} was built without isolated-host-conformance`);
  }
  const config = {
    dir,
    cloud: resolve(cloud),
    cloudPort: +port + 1,
    origin: `http://127.0.0.1:${port}`,
    seed: randomBytes(32).toString('base64url'),
    password: randomBytes(12).toString('base64url'),
  };
  const runtime = join(dir, 'runtime');
  const home = join(dir, 'home');
  for (const path of [join(dir, 'cloud'), runtime, home, join(home, 'AppData/Roaming'), join(home, 'AppData/Local')]) {
    mkdirSync(path, { recursive: true });
  }
  cloudAdmin(config, ['init']);
  config.accountId = cloudAdmin(config, ['local-account-add', LOGIN], config.password + '\n').accountId;
  writeFileSync(join(dir, 'stack.json'), JSON.stringify(config), { mode: 0o600 });

  const children = [];
  const launch = (program, args, env) => {
    const child = spawn(program, args, { env, stdio: ['ignore', 'ignore', 'inherit'], windowsHide: true });
    children.push(child);
    return child;
  };
  let host;
  let stopping = false;
  const stop = async (code = 0) => {
    if (stopping) return;
    stopping = true;
    if (host) {
      // Signing out also removes the Host credential from the OS keyring.
      for (const [type, payload] of [['account.signOut', {}], ['host.shutdown', { force: true }]]) {
        await Promise.race([host.call(type, payload).catch((e) => console.error(type, e.message)), sleep(8000)]);
      }
    }
    for (const child of children) if (child.exitCode === null) child.kill();
    process.exit(code);
  };
  process.once('SIGINT', () => stop());
  process.once('SIGTERM', () => stop());
  try {
    launch(config.cloud, ['private', 'serve'], cloudEnvironment(config));
    await until('the private cloud', () =>
      fetch(`http://127.0.0.1:${config.cloudPort}/health`).then((r) => r.ok, () => false));
    await serveWeb({ root: join(here, '../build/web'), port: +port, cloudPort: config.cloudPort });

    const project = join(dir, 'sample-project');
    mkdirSync(project);
    const git = (...args) => execFileSync('git', ['-C', project, ...args], { stdio: 'ignore', windowsHide: true });
    git('init', '-b', 'main');
    writeFileSync(join(project, 'readme.md'), '# Sample\n');
    git('add', '.');
    git('-c', 'user.name=Sample', '-c', 'user.email=sample@example.test', 'commit', '-m', 'docs: add sample');
    writeFileSync(join(project, 'changed.txt'), 'untracked\n');

    const env = { ...process.env };
    for (const key of Object.keys(env)) {
      if (/^(ALERA_|CLAUDE|CODEX_|COPILOT_|GROK_|OPENCODE_|PI_CODING_|AMP_)/i.test(key)) delete env[key];
    }
    const token = randomUUID();
    const control = join(runtime, 'runtime-host.json');
    launch(
      resolve(alera),
      ['terminal-host', '--runtime-dir', runtime, '--control-file', control, '--token', token,
        '--empty-shutdown-delay-seconds', '3600', '--detached-session-shutdown-delay-seconds', '3600'],
      {
        ...env,
        HOME: home,
        USERPROFILE: home,
        APPDATA: join(home, 'AppData/Roaming'),
        LOCALAPPDATA: join(home, 'AppData/Local'),
        ALERA_TEST_ISOLATED_HOST: '1',
        ALERA_TERMINAL_WORKER_PROCESS: '0',
        ALERA_HOST_LOG: 'warn,resource_conformance=debug',
        ALERA_CLOUD_URL: config.origin,
      },
    );
    const info = await until('the Host', () => {
      try {
        return JSON.parse(readFileSync(control, 'utf8'));
      } catch {
        return null;
      }
    });
    const client = hostClient(info.port, token);
    await client.hello(info.protocolVersion);
    host = client;
    await host.call('mobile.settings.update', { enabled: true, bindHost: '127.0.0.1', port: +port + 2 });
    await host.call('project.register', { path: project, name: 'Sample Project' });
    await host.call('privateCloud.setEnabled', { enabled: true, expectedOrigin: config.origin });
    await host.call('account.signIn.local', { expectedOrigin: config.origin, login: LOGIN, password: config.password });
    const device = await until('the Host key', () =>
      cloudAdmin(config, ['devices', config.accountId]).find((d) => d.kind === 'runtime' && d.keyFingerprintSha256));
    cloudAdmin(config, ['device-policy', config.accountId, 'runtime', device.id, 'relay']);
    await host.call('privateCloud.setEnabled', { enabled: true, expectedOrigin: config.origin });
    await until('the relay connection', async () =>
      (await host.call('privateCloud.status')).relayStatus.state === 'connected');
    console.log(`READY ${config.origin}\nEmail: ${LOGIN}\nPassword: ${config.password}`);
    console.log(`Approve a browser: node ${process.argv[1]} approve ${dir}`);
    console.log(`Stop: node ${process.argv[1]} stop ${dir}`);
    for (const child of children) child.once('exit', () => stop(1));
    // A file works where a background process cannot receive Ctrl+C.
    while (!existsSync(join(dir, 'stop'))) await sleep(500);
    await stop();
  } catch (error) {
    console.error(error.message);
    await stop(1);
  }
}

function approve(dir) {
  const config = JSON.parse(readFileSync(join(resolve(dir), 'stack.json'), 'utf8'));
  const waiting = cloudAdmin(config, ['devices', config.accountId]).filter(
    (d) => d.kind === 'mobile' && d.keyFingerprintSha256 && !d.relayEnabled && !d.revokedAt,
  );
  for (const device of waiting) {
    cloudAdmin(config, ['device-policy', config.accountId, 'mobile', device.id, 'relay']);
    console.log(`Approved ${device.id} ${device.keyFingerprintSha256}`);
  }
  if (!waiting.length) console.log('No browser is waiting for approval.');
}

const [command, ...args] = process.argv.slice(2);
if (command === 'start' && args.length >= 3) await start(...args);
else if (command === 'approve' && args.length === 1) approve(args[0]);
else if (command === 'stop' && args.length === 1) writeFileSync(join(resolve(args[0]), 'stop'), '');
else {
  console.error('Usage: local_stack.mjs start <alera-cloud> <alera> <new-empty-dir> [port] | approve <dir> | stop <dir>');
  process.exit(2);
}
