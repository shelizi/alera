// Runs a disposable stack for the web app: private cloud, isolated Host and
// web server. No real account, project or running Alera Host is involved.
//
//   node local_stack.mjs start <alera-cloud> <alera> <new-empty-dir> [port] [--hosts N] [--host-exe N=PATH] [--web-root PATH]
//   node local_stack.mjs approve <dir>
//   node local_stack.mjs restart-host <dir> <number>
//   node local_stack.mjs stop <dir>
//
// `alera` must be a debug build with the isolated-host-conformance feature: a
// normal Host rewrites the agent hooks in the real user profile.
import { execFileSync, spawn } from 'node:child_process';
import { randomBytes, randomUUID } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { connect, createServer } from 'node:net';
import { dirname, join, parse, resolve } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { serveWeb } from './serve_web.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const LOGIN = 'owner@example.test';

function cloudEnvironment(config) {
  const env = { ...process.env };
  for (const key of Object.keys(env)) if (/^(ALERA_|DATABASE_|.*_PROXY$)/i.test(key)) delete env[key];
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
    timeout: 15000,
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
      const timer = setTimeout(() => {
        pending.delete(id);
        reject(Error(`Timed out calling ${type}`));
      }, 15000);
      pending.set(id, {
        resolve: (value) => { clearTimeout(timer); resolve(value); },
        reject: (error) => { clearTimeout(timer); reject(error); },
      });
      socket.write(JSON.stringify({ id, type, payload }) + '\n', (error) => {
        if (error) {
          pending.delete(id);
          clearTimeout(timer);
          reject(error);
        }
      });
    });
  return { call, socket, hello: (protocolVersion) => call('hello', { protocolVersion, token }) };
}

function startOptions(args) {
  const [cloud, alera, dir, ...flags] = args;
  const port = flags[0] && !flags[0].startsWith('--') ? Number(flags.shift()) : 8480;
  let count = 1;
  let webRoot = join(here, '../build/web');
  const overrides = new Map();
  while (flags.length) {
    const flag = flags.shift();
    const value = flags.shift();
    if (!value) throw Error(`Missing value for ${flag}`);
    if (flag === '--hosts') count = Number(value);
    else if (flag === '--web-root') webRoot = resolve(value);
    else if (flag === '--host-exe') {
      const entry = /^([1-9]\d*)=(.+)$/.exec(value);
      if (!entry || overrides.has(+entry[1])) throw Error(`Invalid or duplicate Host override: ${value}`);
      overrides.set(+entry[1], entry[2]);
    } else throw Error(`Unknown option: ${flag}`);
  }
  if (!Number.isSafeInteger(count) || count < 1 || count > 32 ||
      !Number.isSafeInteger(port) || port < 1024 || port + count + 1 > 65535 ||
      [...overrides.keys()].some((n) => n > count)) {
    throw Error('Use 1-32 Hosts, a valid port range, and overrides for existing Host numbers.');
  }
  const programs = Array.from({ length: count }, (_, i) => resolve(overrides.get(i + 1) ?? alera));
  for (const program of new Set(programs)) {
    // Check the account credential isolation marker as well as the hook guard.
    const image = readFileSync(program);
    if (!image.includes('ALERA_TEST_ISOLATED_HOST') || !image.includes('ALERA_TEST_HOME')) {
      throw Error(`${program} must be a debug build with isolated-host-conformance`);
    }
  }
  return { cloud: resolve(cloud), dir: resolve(dir), port, programs, webRoot };
}

function hostEnvironment(config, home, name) {
  const env = { ...process.env };
  for (const key of Object.keys(env)) {
    if (/^(ALERA_|CLAUDE|CODEX_|COPILOT_|GROK_|GEMINI|GOOGLE_|CURSOR_|OPENCODE_|PI_CODING_|AMP_|CCS_|ANTHROPIC_|OPENAI_|GIT_|.*_PROXY$)/i.test(key)) delete env[key];
  }
  const temporary = join(home, 'tmp');
  const roaming = join(home, 'AppData', 'Roaming');
  const local = join(home, 'AppData', 'Local');
  for (const path of [temporary, roaming, local]) mkdirSync(path, { recursive: true });
  const drive = parse(home).root.replace(/[\\/]$/, '');
  return {
    ...env, HOME: home, USERPROFILE: home, APPDATA: roaming, LOCALAPPDATA: local,
    HOMEDRIVE: drive, HOMEPATH: home.slice(drive.length),
    XDG_CONFIG_HOME: join(home, '.config'), XDG_DATA_HOME: join(home, '.local', 'share'),
    XDG_CACHE_HOME: join(home, '.cache'), XDG_STATE_HOME: join(home, '.local', 'state'),
    TMPDIR: temporary, TEMP: temporary, TMP: temporary,
    ...(name ? { HOSTNAME: name, COMPUTERNAME: name } : {}),
    GIT_CONFIG_NOSYSTEM: '1', GIT_CONFIG_GLOBAL: join(home, '.gitconfig'),
    ALERA_TEST_HOME: home, ALERA_TEST_ISOLATED_HOST: '1',
    ALERA_TERMINAL_WORKER_PROCESS: '0', ALERA_HOST_LOG: 'warn,resource_conformance=debug',
    ALERA_CLOUD_URL: config.origin,
  };
}

async function checkPort(port) {
  await new Promise((done, fail) => {
    const socket = createServer();
    socket.on('error', fail);
    socket.listen(port, '127.0.0.1', () => socket.close(done));
  });
}

function launch(program, args, env, cwd) {
  const child = spawn(program, args, { cwd, env, stdio: ['ignore', 'ignore', 'inherit'], windowsHide: true });
  const task = { child, exited: false };
  task.done = new Promise((done) => {
    const finish = (reason) => {
      task.exited = true;
      task.reason = reason;
      done();
    };
    child.once('error', (e) => finish(e.message));
    child.once('exit', (code, signal) => finish(signal ?? code));
  });
  return task;
}

function checkChild(task, label) {
  if (task.exited) throw Error(`${label} exited (${task.reason})`);
}

async function stopChild(task, label) {
  if (!task) return;
  for (const signal of [undefined, 'SIGTERM', 'SIGKILL']) {
    if (task.exited) break;
    if (signal) task.child.kill(signal);
    await Promise.race([task.done, sleep(2500, undefined, { ref: false })]);
  }
  if (!task.exited) throw Error(`${label} did not exit`);
}

async function stopHost(host, signOut) {
  try {
    if (host.client && !host.task.exited) {
      const call = async (type, payload) => {
        try {
          await Promise.race([
            host.client.call(type, payload),
            sleep(5000, undefined, { ref: false }).then(() => { throw Error('timed out'); }),
          ]);
        } catch (error) {
          console.error(`${host.name}: ${type}: ${error.message}`);
        }
      };
      if (signOut) await call('account.signOut', {});
      await call('host.shutdown', { force: true });
    }
  } finally {
    host.client?.socket.destroy();
    host.client = undefined;
    await stopChild(host.task, host.name);
  }
}

async function startHost(config, host, enroll) {
  const token = randomUUID();
  host.task = launch(
    host.program,
    ['terminal-host', '--runtime-dir', host.runtime, '--control-file', host.control, '--token', token,
      '--empty-shutdown-delay-seconds', '3600', '--detached-session-shutdown-delay-seconds', '3600'],
    host.env, host.dir,
  );
  const info = await until(host.name, () => {
    checkChild(host.task, host.name);
    try {
      const info = JSON.parse(readFileSync(host.control, 'utf8'));
      return info.token === token && info.pid === host.task.child.pid ? info : null;
    } catch {
      return null;
    }
  });
  host.client = hostClient(info.port, token);
  await host.client.hello(info.protocolVersion);
  host.controlPort = info.port;
  if (enroll) {
    const call = host.client.call;
    await call('mobile.settings.update', { enabled: true, bindHost: '127.0.0.1', port: host.mobilePort });
    await call('project.register', { path: host.project, name: host.projectName });
    await call('privateCloud.setEnabled', { enabled: true, expectedOrigin: config.origin });
    const devices = () => cloudAdmin(config, ['devices', config.accountId]);
    const known = new Set(devices().filter((d) => d.kind === 'runtime').map((d) => d.id));
    await call('account.signIn.local', { expectedOrigin: config.origin, login: LOGIN, password: config.password });
    const device = await until(`${host.name}'s new device key`, () => {
      const added = devices().filter((d) => d.kind === 'runtime' && d.keyFingerprintSha256 && !known.has(d.id));
      if (added.length > 1) throw Error('More than one runtime enrolled during Host setup');
      return added[0];
    });
    host.runtimeId = device.id;
    cloudAdmin(config, ['device-policy', config.accountId, 'runtime', host.runtimeId, 'relay']);
    await call('privateCloud.setEnabled', { enabled: true, expectedOrigin: config.origin });
    // A qualifying binary must store this login in the disposable runtime.
    if (!readdirSync(host.runtime).some((name) => /^alera-account\..+\.credentials\.json$/.test(name))) {
      throw Error(`${host.name} did not write an isolated account credential`);
    }
  }
  await until(`${host.name}'s relay connection`, async () =>
    (await host.client.call('privateCloud.status')).relayStatus.state === 'connected');
  console.log(`${enroll ? 'HOST READY' : 'HOST RESTARTED'} ${host.name} ${host.runtimeId} control=${host.controlPort} mobile=${host.mobilePort}`);
}

async function start(args) {
  let { cloud, dir, port, programs, webRoot } = startOptions(args);
  mkdirSync(dir, { recursive: true });
  dir = realpathSync(dir);
  if (readdirSync(dir).length) throw Error(`${dir} is not empty`);
  const config = {
    dir, cloud, cloudPort: port + 1, origin: `http://127.0.0.1:${port}`,
    seed: randomBytes(32).toString('base64url'), password: randomBytes(12).toString('base64url'),
  };
  const manifest = join(dir, 'stack.json');
  const hosts = [];
  let cloudTask;
  let web;
  const webSockets = new Set();
  let stopping = false;
  const requestStop = () => { stopping = true; };
  // Reserve the empty directory before starting any child.
  writeFileSync(manifest, JSON.stringify(config), { mode: 0o600, flag: 'wx' });
  process.once('SIGINT', requestStop);
  process.once('SIGTERM', requestStop);
  const multi = programs.length > 1;
  const cloudDir = join(dir, 'cloud');
  const hostsDir = join(dir, 'hosts');
  try {
    for (let offset = 1; offset <= programs.length + 1; offset++) await checkPort(port + offset);
    web = await serveWeb({ root: webRoot, port, cloudPort: config.cloudPort });
    web.on('connection', (socket) => {
      webSockets.add(socket);
      socket.once('close', () => webSockets.delete(socket));
    });
    mkdirSync(cloudDir);
    cloudAdmin(config, ['init']);
    config.accountId = cloudAdmin(config, ['local-account-add', LOGIN], config.password + '\n').accountId;
    writeFileSync(manifest, JSON.stringify(config));
    cloudTask = launch(cloud, ['private', 'serve'], cloudEnvironment(config), cloudDir);
    await until('the private cloud', () => {
      checkChild(cloudTask, 'Private cloud');
      return fetch(`http://127.0.0.1:${config.cloudPort}/health`, { signal: AbortSignal.timeout(1000) })
        .then((r) => r.ok, () => false);
    });
    for (let i = 0; i < programs.length && !stopping; i++) {
      const number = i + 1;
      const hostDir = multi ? join(hostsDir, String(number)) : dir;
      const home = join(hostDir, 'home');
      const project = join(hostDir, 'sample-project');
      const runtime = join(hostDir, 'runtime');
      const name = `Host ${number}`;
      const env = hostEnvironment(config, home, multi ? name : null);
      const projectName = multi ? `Sample Project ${number}` : 'Sample Project';
      mkdirSync(runtime);
      mkdirSync(project);
      const git = (...args) => execFileSync('git', ['-C', project, ...args], { env, stdio: 'ignore', windowsHide: true });
      git('init', '-b', 'main');
      writeFileSync(join(project, 'readme.md'), `# ${multi ? projectName : 'Sample'}\n`);
      git('add', '.');
      git('-c', 'user.name=Sample', '-c', 'user.email=sample@example.test', 'commit', '-m', 'docs: add sample');
      writeFileSync(join(project, 'changed.txt'), 'untracked\n');
      const host = { name, dir: hostDir, program: programs[i], env, project, projectName, runtime,
        control: join(runtime, 'runtime-host.json'), mobilePort: port + 2 + i };
      hosts.push(host);
      await startHost(config, host, true);
    }
    if (!stopping) {
      console.log(`READY ${config.origin}\nEmail: ${LOGIN}\nPassword: ${config.password}`);
      console.log(`Approve a browser: node ${process.argv[1]} approve ${dir}`);
      console.log(`Stop: node ${process.argv[1]} stop ${dir}`);
    }
    const stopFile = join(dir, 'stop');
    while (!stopping && !existsSync(stopFile)) {
      checkChild(cloudTask, 'Private cloud');
      for (const [i, host] of hosts.entries()) {
        const restart = join(dir, `restart-host-${i + 1}`);
        checkChild(host.task, host.name);
        if (existsSync(restart)) {
          rmSync(restart);
          await stopHost(host, false);
          await startHost(config, host, false);
        }
      }
      await sleep(200);
    }
  } finally {
    const outcomes = await Promise.allSettled(hosts.map((host) => stopHost(host, true)));
    const stopped = await Promise.allSettled([stopChild(cloudTask, 'Private cloud')]);
    web?.close();
    for (const socket of webSockets) socket.destroy();
    for (const result of [...outcomes, ...stopped]) {
      if (result.status === 'rejected') {
        console.error(result.reason.message);
        process.exitCode = 1;
      }
    }
    // Every path removed here is a direct child of the reserved, resolved run
    // directory. Keep the legacy single Host layout for existing callers.
    if (multi && outcomes.every((r) => r.status === 'fulfilled') && stopped[0].status === 'fulfilled') {
      for (const path of [hostsDir, cloudDir]) {
        if (existsSync(path) && realpathSync(path) !== path) throw Error('Run directory was moved or redirected');
        rmSync(path, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
      }
    }
    for (const host of hosts) {
      if (host.task?.exited && existsSync(host.runtime)) {
        for (const name of readdirSync(host.runtime)) {
          if (/^alera-account\..+\.credentials\.json(?:\.tmp)?$/.test(name)) rmSync(join(host.runtime, name), { force: true });
        }
      }
    }
    rmSync(manifest, { force: true });
    rmSync(join(dir, 'stop'), { force: true });
    for (let i = 1; i <= programs.length; i++) rmSync(join(dir, `restart-host-${i}`), { force: true });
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
try {
  if (command === 'start' && args.length >= 3) await start(args);
  else if (command === 'approve' && args.length === 1) approve(args[0]);
  else if (command === 'stop' && args.length === 1) writeFileSync(join(resolve(args[0]), 'stop'), '');
  else if (command === 'restart-host' && args.length === 2 && /^(?:[1-9]|[12][0-9]|3[012])$/.test(args[1])) {
    writeFileSync(join(resolve(args[0]), `restart-host-${args[1]}`), '');
  } else {
    console.error('Usage: local_stack.mjs start <alera-cloud> <alera> <new-empty-dir> [port] [--hosts N] [--host-exe N=PATH] [--web-root PATH] | approve <dir> | restart-host <dir> <number> | stop <dir>');
    process.exitCode = 2;
  }
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
}
