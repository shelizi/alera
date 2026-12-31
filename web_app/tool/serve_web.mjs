// Serves the built web app and proxies /v1, /health and /.well-known to a
// loopback private cloud, so the page and the API share one origin.
// Local prototype only: use a TLS reverse proxy for any real deployment.
import { createReadStream, statSync } from 'node:fs';
import { createServer, request } from 'node:http';
import { connect } from 'node:net';
import { extname, join, normalize, resolve, sep } from 'node:path';
import { pathToFileURL } from 'node:url';

const TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.json': 'application/json',
  '.wasm': 'application/wasm',
  '.png': 'image/png',
  '.ttf': 'font/ttf',
  '.otf': 'font/otf',
};
const POLICY = [
  "default-src 'self'",
  "script-src 'self' 'wasm-unsafe-eval'",
  "style-src 'self' 'unsafe-inline'",
  "img-src 'self' data: blob:",
  // Flutter downloads fallback glyphs, including Chinese, from this host.
  "connect-src 'self' https://fonts.gstatic.com",
  "font-src 'self' https://fonts.gstatic.com",
  "worker-src 'self' blob:",
  "object-src 'none'",
  "base-uri 'self'",
  "form-action 'self'",
  "frame-ancestors 'none'",
].join('; ');
export const HEADERS = {
  'content-security-policy': POLICY,
  'cross-origin-opener-policy': 'same-origin',
  'cross-origin-resource-policy': 'same-origin',
  'permissions-policy': 'camera=(), geolocation=(), microphone=(), payment=(), serial=(), usb=()',
  'referrer-policy': 'no-referrer',
  'x-content-type-options': 'nosniff',
};

const isApi = (path) => /^\/(v1\/|health$|\.well-known\/)/.test(path);

export function serveWeb({ root, port, cloudPort }) {
  const base = resolve(root);
  const server = createServer((incoming, outgoing) => {
    let path;
    try {
      path = decodeURIComponent(new URL(incoming.url, 'http://localhost').pathname);
    } catch {
      return outgoing.writeHead(400).end();
    }
    if (isApi(path)) {
      const upstream = request(
        {
          host: '127.0.0.1',
          port: cloudPort,
          method: incoming.method,
          path: incoming.url,
          headers: incoming.headers,
        },
        (response) => {
          outgoing.writeHead(response.statusCode, response.headers);
          response.pipe(outgoing);
        },
      );
      upstream.on('error', () => {
        if (!outgoing.headersSent) outgoing.writeHead(502);
        outgoing.end();
      });
      return incoming.pipe(upstream);
    }
    const file = normalize(join(base, path === '/' ? 'index.html' : path));
    let info;
    try {
      info = file.startsWith(base + sep) ? statSync(file) : null;
    } catch {
      info = null;
    }
    if (!info?.isFile()) return outgoing.writeHead(404).end();
    outgoing.writeHead(200, {
      'content-type': TYPES[extname(file)] ?? 'application/octet-stream',
      'content-length': info.size,
      'cache-control': 'no-cache',
      ...HEADERS,
    });
    createReadStream(file).pipe(outgoing);
  });
  server.on('upgrade', (incoming, client, head) => {
    if (!incoming.url.startsWith('/v1/relay/')) return client.destroy();
    const upstream = connect(cloudPort, '127.0.0.1', () => {
      const lines = [`${incoming.method} ${incoming.url} HTTP/1.1`];
      for (let i = 0; i < incoming.rawHeaders.length; i += 2) {
        lines.push(`${incoming.rawHeaders[i]}: ${incoming.rawHeaders[i + 1]}`);
      }
      upstream.write(lines.join('\r\n') + '\r\n\r\n');
      if (head.length) upstream.write(head);
      upstream.pipe(client).pipe(upstream);
    });
    upstream.on('error', () => client.destroy());
    client.on('error', () => upstream.destroy());
  });
  return new Promise((done, fail) => {
    server.once('error', fail);
    server.listen(port, '127.0.0.1', () => done(server));
  });
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [root, port = '8480', cloudPort = '6769'] = process.argv.slice(2);
  if (!root) {
    console.error('Usage: node serve_web.mjs <build/web> [port=8480] [cloud-port=6769]');
    process.exit(2);
  }
  await serveWeb({ root, port: +port, cloudPort: +cloudPort });
  console.log(`http://127.0.0.1:${port}`);
}
