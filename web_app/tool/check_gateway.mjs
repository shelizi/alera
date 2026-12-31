// Checks the deployed Caddy configuration without containers or certificates:
//
//   node check_gateway.mjs <caddy>
//
// It runs copies of the real files on loopback ports against a stub API, so a
// route the private server gains but the gateway does not forward is reported.
import { execFileSync, spawn } from 'node:child_process';
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer, request } from 'node:http';
import { request as secureRequest } from 'node:https';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { HEADERS } from './serve_web.mjs';

const caddy = process.argv[2];
if (!caddy) {
  console.error('Usage: node check_gateway.mjs <caddy>');
  process.exit(2);
}
const cloud = join(dirname(fileURLToPath(import.meta.url)), '../../cloud');
const temp = mkdtempSync(join(tmpdir(), 'alera-gateway-'));
const web = join(temp, 'web');
const unix = (path) => path.replaceAll('\\', '/');
const failures = [];
let checks = 0;
const expect = (what, actual, wanted) => {
  checks++;
  if (actual !== wanted) failures.push(`${what}: expected ${wanted}, got ${actual}`);
};

const stub = createServer((incoming, outgoing) => {
  incoming.resume();
  outgoing.setHeader('x-stub', incoming.headers['x-alera-client-ip'] ?? 'missing');
  outgoing.end('api');
});
stub.on('upgrade', (incoming, socket) => {
  socket.end('HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\r\n');
});

async function freePort() {
  const server = createServer();
  await new Promise((done) => server.listen(0, '127.0.0.1', done));
  const { port } = server.address();
  await new Promise((done) => server.close(done));
  return port;
}

function call(port, path, { method = 'GET', headers = {}, tls = false } = {}) {
  return new Promise((done, fail) => {
    const send = tls ? secureRequest : request;
    const outgoing = send(
      // Taken literally, so a path like /../ reaches the gateway unchanged.
      { host: '127.0.0.1', port, path, method, headers, servername: 'localhost', rejectUnauthorized: false },
      (response) => {
        const parts = [];
        response.on('data', (part) => parts.push(part));
        response.on('end', () =>
          done({ status: response.statusCode, headers: response.headers, body: Buffer.concat(parts).toString() }));
      },
    );
    outgoing.on('upgrade', (response, socket) => {
      socket.destroy();
      done({ status: response.statusCode, headers: response.headers, body: '' });
    });
    outgoing.on('error', fail);
    outgoing.end();
  });
}

async function gateway(name, stubPort, edits, environment, probe) {
  const [http, https] = [await freePort(), await freePort()];
  const directory = mkdtempSync(join(temp, 'config-'));
  const localize = (text) =>
    text
      .replaceAll('127.0.0.1:6769', `127.0.0.1:${stubPort}`)
      .replaceAll('/srv/alera-web', unix(web))
      .replaceAll('/etc/caddy/', `${unix(directory)}/`);
  let main = readFileSync(join(cloud, 'deploy/private', name), 'utf8').replaceAll('\r\n', '\n')
    .replaceAll(':8080', `:${http}`)
    .replace('http_port 8080', `http_port ${http}`)
    .replace('https_port 8443', `https_port ${https}`);
  for (const [from, to] of edits) {
    if (!main.includes(from)) throw Error(`${name} no longer contains ${from}`);
    main = main.replace(from, to);
  }
  writeFileSync(join(directory, name), localize(main));
  writeFileSync(join(directory, 'alera-api.caddy'),
    localize(readFileSync(join(cloud, 'deploy/private/alera-api.caddy'), 'utf8')));
  const env = { ...process.env, XDG_DATA_HOME: temp, XDG_CONFIG_HOME: temp, ...environment };
  const config = ['--config', join(directory, name), '--adapter', 'caddyfile'];
  execFileSync(caddy, ['validate', ...config], { env, stdio: 'pipe', windowsHide: true });
  let log = '';
  const child = spawn(caddy, ['run', ...config], { env, stdio: ['ignore', 'ignore', 'pipe'], windowsHide: true });
  child.stderr.on('data', (part) => (log += part));
  try {
    for (let attempt = 0; ; attempt++) {
      // The certificate is created after the ports open.
      const ready = [call(http, '/health')];
      if (name === 'Caddyfile.https') ready.push(call(https, '/', { tls: true, headers: { host: 'localhost' } }));
      if (await Promise.all(ready).catch(() => null)) break;
      if (attempt > 50 || child.exitCode !== null) throw Error(`Caddy did not start: ${log.slice(-2000)}`);
      await sleep(100);
    }
    await probe({ http, https });
  } finally {
    child.kill();
    if (child.exitCode === null) await new Promise((done) => child.once('exit', done));
  }
}

async function apiRoutes(port, options) {
  const source = readFileSync(join(cloud, 'src/private_api.rs'), 'utf8');
  const routes = [...source.matchAll(/\.route\(\s*"([^"]+)"/g)].map((match) => match[1].replace(/\{\w+\}/g, '7'));
  if (routes.length < 15) throw Error('Could not read the routes of the private server');
  for (const route of routes) expect(route, (await call(port, route, options)).body, 'api');
  const socket = await call(port, '/v1/relay/host', {
    ...options,
    headers: { ...options?.headers, connection: 'Upgrade', upgrade: 'websocket' },
  });
  expect('websocket', socket.status, 101);
  for (const path of ['/v1/mcp', '/v1/admin', '/v1/devices/other', '/nothing']) {
    expect(path, (await call(port, path, options)).status, 404);
  }
}

async function pages(port, options) {
  const index = await call(port, '/', options);
  expect('/', `${index.status} ${index.body}`, '200 page');
  for (const [name, value] of Object.entries({ ...HEADERS, 'cache-control': 'no-cache' })) {
    expect(`header ${name}`, index.headers[name], value);
  }
  expect('server header', index.headers.server, undefined);
  const script = await call(port, '/main.dart.js', { ...options, headers: { ...options?.headers, 'accept-encoding': 'gzip' } });
  // Windows reads the type from its registry, where it has the older name.
  expect('script type', /^(text|application)\/javascript/.test(script.headers['content-type']), true);
  expect('script compression', script.headers['content-encoding'], 'gzip');
  // The wasm build's entrypoint is a module and its payload a wasm binary;
  // both reject anything but their exact types under nosniff. The fixtures
  // are larger than Caddy's 512-byte compression threshold.
  const moduleScript = await call(port, '/main.dart.mjs', { ...options, headers: { ...options?.headers, 'accept-encoding': 'gzip' } });
  expect('module script type', moduleScript.headers['content-type'], 'text/javascript; charset=utf-8');
  expect('module script compression', moduleScript.headers['content-encoding'], 'gzip');
  const appWasm = await call(port, '/main.dart.wasm', { ...options, headers: { ...options?.headers, 'accept-encoding': 'gzip' } });
  expect('app wasm type', appWasm.headers['content-type'], 'application/wasm');
  expect('app wasm compression', appWasm.headers['content-encoding'], 'gzip');
  expect('wasm type', (await call(port, '/canvaskit/canvaskit.wasm', options)).headers['content-type'], 'application/wasm');
  for (const path of ['/.last_build_id', '/canvaskit/', '/../secret.txt', '/..%2fsecret.txt', '/%2e%2e/secret.txt', '/..%5csecret.txt']) {
    const reply = await call(port, path, options);
    expect(path, [400, 404].includes(reply.status) && !reply.body.includes('secret'), true);
  }
  expect('POST /', (await call(port, '/', { ...options, method: 'POST' })).status, 404);
}

try {
  await new Promise((done) => stub.listen(0, '127.0.0.1', done));
  const stubPort = stub.address().port;
  writeFileSync(join(temp, 'secret.txt'), 'secret');
  await gateway('Caddyfile', stubPort, [], {}, async ({ http }) => {
    expect('/ without the web app', (await call(http, '/')).status, 404);
    await apiRoutes(http);
  });

  mkdirSync(join(web, 'canvaskit'), { recursive: true });
  writeFileSync(join(web, 'index.html'), 'page');
  writeFileSync(join(web, 'main.dart.js'), '// script\n'.repeat(500));
  writeFileSync(join(web, 'main.dart.mjs'), '// module\n'.repeat(500));
  writeFileSync(join(web, 'main.dart.wasm'), 'wasm-binary\n'.repeat(100));
  writeFileSync(join(web, 'canvaskit/canvaskit.wasm'), 'wasm');
  writeFileSync(join(web, '.last_build_id'), 'secret');
  await gateway('Caddyfile', stubPort, [], {}, async ({ http }) => {
    await apiRoutes(http);
    await pages(http);
  });

  const forwarded = { headers: { 'x-alera-forwarded-ip': '198.51.100.7' } };
  await gateway('Caddyfile.forwarded', stubPort, [], { ALERA_PRIVATE_TRUSTED_PROXY_IP: '127.0.0.1' }, async ({ http }) => {
    await apiRoutes(http, forwarded);
    await pages(http, forwarded);
    expect('forwarded client', (await call(http, '/v1/account', forwarded)).headers['x-stub'], '198.51.100.7');
  });
  await gateway('Caddyfile.forwarded', stubPort, [], { ALERA_PRIVATE_TRUSTED_PROXY_IP: '192.0.2.1' }, async ({ http }) => {
    expect('page through an unknown proxy', (await call(http, '/')).status, 403);
  });

  // Caddy signs the certificate itself and leaves the system trust store alone.
  const local = [['auto_https disable_redirects', 'auto_https disable_redirects\n\tskip_install_trust\n\tlocal_certs']];
  const secure = { tls: true, headers: { host: 'localhost' } };
  for (const [allowed, probe] of [
    ['127.0.0.1/32', async ({ http, https }) => {
      const redirect = await call(http, '/main.dart.js', { headers: { host: 'localhost' } });
      expect('http redirect', `${redirect.status} ${redirect.headers.location}`, '308 https://localhost/main.dart.js');
      await apiRoutes(https, secure);
      await pages(https, secure);
      expect('hsts', (await call(https, '/', secure)).headers['strict-transport-security'], 'max-age=31536000');
    }],
    ['192.0.2.0/24', async ({ https }) => {
      expect('page outside the allowlist', (await call(https, '/', secure)).status, 403);
      expect('api outside the allowlist', (await call(https, '/v1/account', secure)).status, 403);
    }],
  ]) {
    await gateway('Caddyfile.https', stubPort, local,
      { ALERA_PRIVATE_DOMAIN: 'localhost', ALERA_PRIVATE_ALLOWED_CIDRS: allowed }, probe);
  }
} catch (error) {
  failures.push(error.stderr?.toString() || error.stack);
} finally {
  stub.closeAllConnections();
  stub.close();
  rmSync(temp, { recursive: true, force: true });
}
for (const failure of failures) console.error(failure);
console.log(failures.length ? `${failures.length} problems` : `${checks} checks passed`);
process.exitCode = failures.length ? 1 : 0;
