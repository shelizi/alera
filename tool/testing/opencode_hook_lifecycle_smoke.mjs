import fs from 'node:fs/promises';
import assert from 'node:assert/strict';

for (const key of Object.keys(process.env)) {
  if (key.startsWith('ALERA_')) delete process.env[key];
}
Object.assign(process.env, {
  ALERA_AGENT_HOOK_PORT: '1', ALERA_AGENT_HOOK_TOKEN: 'fixture',
  ALERA_TERMINAL_SESSION_ID: 'fixture', ALERA_WORKSPACE_ID: 'fixture', ALERA_TAB_ID: 'fixture',
});
let emitted = [];
globalThis.fetch = async (url, options) => {
  emitted.push({ url, ...JSON.parse(options.body).payload });
  return { ok: true };
};
const types = () => emitted.map(event => event.hook_event_name);
const session = 'session-1';
for (const implementation of ['rust', 'dart']) {
  const load = async kind => {
    const path = implementation === 'rust'
      ? `rust/alera-cli/src/agent_status/integration_plugins/${kind}.js`
      : `lib/src/features/agent_status/infra/managed_hooks/${kind}_managed_agent_hook.dart`;
    let source = await fs.readFile(path, 'utf8');
    if (implementation === 'dart') source = source.match(/r'''([\s\S]*?)'''/)[1];
    return import('data:text/javascript;base64,' + Buffer.from(source).toString('base64'));
  };
  const v1 = await load('opencode');
  const hooks = await v1.AleraOpenCodeStatusPlugin({ client: { session: { get: async ({ path }) => ({ data: { id: path.id } }) } } });
  emitted = [];
  for (const type of ['session.status', 'permission.asked', 'permission.replied', 'question.asked', 'question.rejected', 'session.idle']) {
    await hooks.event({ event: { type, properties: { sessionID: session, status: { type: 'busy' } } } });
  }
  assert.deepEqual(types(), ['SessionBusy', 'PermissionRequest', 'SessionBusy', 'AskUserQuestion', 'SessionBusy', 'SessionIdle']);
  assert(emitted.every(event => event.url.endsWith('/hook/opencode')));

  const v2 = await load('opencode2');
  let complete;
  const finished = new Promise(resolve => { complete = resolve; });
  let signal;
  emitted = [];
  const cleanup = v2.default.setup({
    session: { get: async ({ sessionID }) => ({ id: sessionID }) },
    event: { subscribe: ({ signal: subscribedSignal }) => {
      signal = subscribedSignal;
      return (async function* () {
        for (const type of ['session.execution.started', 'permission.asked', 'permission.replied', 'form.created', 'form.cancelled', 'session.execution.succeeded', 'session.execution.started', 'session.execution.failed', 'session.execution.started', 'session.execution.interrupted']) {
          yield { type, sessionId: session, data: {} };
        }
        complete();
      })();
    } },
  });
  assert.equal(typeof cleanup, 'function', 'setup must not wait for the stream');
  await finished;
  assert.deepEqual(types(), ['SessionBusy', 'PermissionRequest', 'SessionBusy', 'AskUserQuestion', 'SessionBusy', 'SessionIdle', 'SessionBusy', 'SessionIdle', 'SessionBusy', 'SessionIdle']);
  assert.deepEqual(emitted.filter(e => e.status).map(e => e.status), ['error', 'cancelled']);
  assert(emitted.every(e => e.url.endsWith('/hook/opencode2') && e.sessionId === session));
  cleanup();
  assert(signal.aborted);

  // Canonical managed v2 launches keep their saved v1 profile ID, while
  // legacy explicit v2 launches keep the distinct historical provider ID.
  process.env.ALERA_OPENCODE_HOOK_AGENT = 'opencode';
  let canonicalComplete;
  const canonicalFinished = new Promise(resolve => { canonicalComplete = resolve; });
  emitted = [];
  const canonicalStop = v2.default.setup({
    session: { get: async ({ sessionID }) => ({ id: sessionID }) },
    event: { subscribe: async function* () {
      yield { type: 'session.execution.started', sessionId: session };
      yield { type: 'session.execution.succeeded', sessionId: session };
      canonicalComplete();
    } },
  });
  await canonicalFinished;
  canonicalStop();
  assert.deepEqual(types(), ['SessionBusy', 'SessionIdle']);
  assert(emitted.every(event => event.url.endsWith('/hook/opencode')));
  delete process.env.ALERA_OPENCODE_HOOK_AGENT;

  // Shared services must not subscribe under the initiating tab's identity.
  process.argv.push('--service');
  try {
    const ignored = v2.default.setup({ event: { subscribe: () => { throw Error('shared server subscribed'); } } });
    assert.equal(ignored, undefined);
  } finally { process.argv.pop(); }

  let release;
  const gate = new Promise(resolve => { release = resolve; });
  let disposed;
  const stopped = new Promise(resolve => { disposed = resolve; });
  emitted = [];
  const stop = v2.default.setup({ event: { subscribe: () => (async function* () {
    try {
      await gate;
      yield { type: 'session.execution.started', sessionId: session };
    } finally { disposed(); }
  })() } });
  stop();
  release();
  await stopped;
  assert.deepEqual(emitted, [], 'late event after cleanup must be ignored');
  console.log(`${implementation}: v1 and v2 lifecycle, routing, shared-server guard and cleanup passed`);
}
