part of '../managed_agent_hook_installer.dart';

final _openCode2ManagedAgentHookAdapter = _ManagedAgentHookAdapter(
  managedArtifact: (service) => service._opencode2Artifact(),
);

extension _OpenCode2ManagedAgentHook on ManagedAgentHookInstallService {
  _ManagedHookArtifact _opencode2Artifact() {
    return _ManagedHookArtifact(
      agentType: .opencode2,
      label: 'OpenCode 2 status plugin',
      path: p.join(
        _opencode2ConfigDir(),
        'plugins',
        'alera-agent-status-v2.js',
      ),
      content: _opencode2PluginSource(),
    );
  }

  String _opencode2ConfigDir() {
    final fromEnv = _environment['OPENCODE_CONFIG_DIR']?.trim();
    if (fromEnv != null && fromEnv.isNotEmpty) {
      return fromEnv;
    }
    if (_platform == ManagedAgentHookPlatform.windows) {
      final appData = _environment['APPDATA']?.trim();
      if (appData != null && appData.isNotEmpty) {
        return p.join(appData, 'opencode');
      }
    }
    return p.join(_homeDirectory, '.config', 'opencode');
  }

  String _opencode2PluginSource() => aleraOpenCode2StatusPluginSource();
}

String aleraOpenCode2StatusPluginSource() => r'''
// ALERA_AGENT_STATUS_MANAGED_FILE
// OpenCode v2 plugin (default export with setup + event.subscribe).
let lastStatus = "idle";
let lastSessionId = null;
let readTitleSession = null;
const titleSessionContextById = new Map();
let nameSession = null;

// The answer holds a name only when the work has a new one. OpenCode shows it
// in place of the title it would make up.
async function takeName(response, sessionId) {
  try {
    if (response.status !== 200 || !sessionId || !nameSession) return;
    const title = (await response.json())?.sessionTitle;
    if (typeof title === "string" && title) await nameSession(sessionId, title);
  } catch {}
}

async function titleSessionContext(payload) {
  const id = payload?.sessionId ?? payload?.sessionID;
  if (!id || !readTitleSession) return { agentTitleIgnore: true };
  if (titleSessionContextById.has(id)) return titleSessionContextById.get(id);
  let timer;
  try {
    const result = await Promise.race([
      readTitleSession(id),
      new Promise((_, reject) => {
        timer = setTimeout(() => reject(new Error("session lookup timeout")), 250);
      }),
    ]);
    const info = result?.data ?? result;
    if (info?.id !== id) return { agentTitleIgnore: true };
    const context = info.parentID ? { parent_session_id: info.parentID } : {};
    if (titleSessionContextById.size >= 128) {
      titleSessionContextById.delete(titleSessionContextById.keys().next().value);
    }
    titleSessionContextById.set(id, context);
    return context;
  } catch {
    // Presence still flows when ancestry is unknown, but titles must not guess.
    return { agentTitleIgnore: true };
  } finally {
    clearTimeout(timer);
  }
}

function endpointPath() {
  if (process.env.ALERA_AGENT_HOOK_ENDPOINT) return process.env.ALERA_AGENT_HOOK_ENDPOINT;
  if (!process.env.ALERA_RUNTIME_DIR) return null;
  const suffix = process.platform === "win32" ? "endpoint.cmd" : "endpoint.env";
  return `${process.env.ALERA_RUNTIME_DIR}/agent-hooks/${suffix}`;
}

async function loadEndpointEnv() {
  const fs = await import("node:fs");
  const path = endpointPath();
  if (path && fs.existsSync(path)) {
    for (const line of fs.readFileSync(path, "utf8").split(/\r?\n/)) {
      const match = line.match(/^(?:set\s+)?([A-Z0-9_]+)=(.*)$/);
      if (match) process.env[match[1]] = match[2].replace(/\r$/, "");
    }
  }
}

async function post(eventName, payload = {}) {
  // Host-owned canonical v2 launch keeps its original OpenCode profile ID.
  const canonical = process.env.ALERA_OPENCODE_HOOK_AGENT === "opencode";
  await loadEndpointEnv();
  const { ALERA_AGENT_HOOK_PORT: port, ALERA_AGENT_HOOK_TOKEN: token } = process.env;
  const terminalSessionId = process.env.ALERA_TERMINAL_SESSION_ID;
  const workspaceId = process.env.ALERA_WORKSPACE_ID;
  const tabId = process.env.ALERA_TAB_ID;
  if (!port || !token || !terminalSessionId || !workspaceId || !tabId) return;
  const titleContext = await titleSessionContext(payload);
  const attempts = eventName === "SessionIdle" ? 3 : 1;
  for (let attempt = 0; attempt < attempts; attempt++) {
    try {
      const response = await fetch(canonical ? `http://127.0.0.1:${port}/hook/opencode` : `http://127.0.0.1:${port}/hook/opencode2`, {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          "X-Alera-Agent-Hook-Token": token,
        },
        body: JSON.stringify({
          terminalSessionId,
          workspaceId,
          tabId,
          payload: { hook_event_name: eventName, ...payload, ...titleContext },
        }),
        signal:
          typeof AbortSignal !== "undefined" && AbortSignal.timeout
            ? AbortSignal.timeout(1000)
            : undefined,
      });
      if (response.ok) return takeName(response, payload?.sessionId);
    } catch {}
    if (attempt + 1 < attempts) {
      await new Promise((resolve) => setTimeout(resolve, 50 * (attempt + 1)));
    }
  }
}

async function setStatus(status, sessionId) {
  if (lastStatus === status && lastSessionId === sessionId) return;
  lastStatus = status;
  lastSessionId = sessionId;
  await post(status === "busy" ? "SessionBusy" : "SessionIdle", { sessionId });
}

function statusType(event) {
  return event?.data?.status?.type ?? event?.status?.type ?? null;
}

function textFromInputAdmitted(event) {
  const text = event?.data?.input?.data?.text;
  return typeof text === "string" && text.trim() ? text : null;
}

function textFromSessionTextEnded(event) {
  const text = event?.data?.text ?? event?.data?.part?.text;
  return typeof text === "string" && text.trim() ? text : null;
}

async function handleEvent(event) {
  if (!event?.type) return;
  const sessionId = event.sessionID ?? event.sessionId ?? event.data?.sessionID ?? event.data?.sessionId;

  if (event.type === "permission.asked" || event.type === "question.asked" || event.type === "form.created") {
    lastStatus = "waiting";
    lastSessionId = sessionId ?? lastSessionId;
    await post(event.type === "permission.asked" ? "PermissionRequest" : "AskUserQuestion", { ...event.data, sessionId });
    return;
  }
  if (["permission.replied", "permission.rejected", "question.replied", "question.rejected", "form.replied", "form.cancelled"].includes(event.type)) {
    await setStatus("busy", sessionId ?? lastSessionId);
    return;
  }
  if (event.type === "session.execution.started") {
    await setStatus("busy", sessionId);
    return;
  }
  if (event.type === "session.execution.succeeded") {
    await setStatus("idle", sessionId);
    return;
  }
  if (event.type === "session.execution.failed" || event.type === "session.execution.interrupted") {
    lastStatus = "idle";
    lastSessionId = sessionId;
    await post("SessionIdle", { sessionId, status: event.type === "session.execution.failed" ? "error" : "cancelled" });
    return;
  }
  if (event.type === "session.input.admitted") {
    const text = textFromInputAdmitted(event);
    if (text) await post("MessagePart", { role: "user", text, sessionId });
    await setStatus("busy", sessionId);
    return;
  }
  if (event.type === "session.text.ended") {
    const text = textFromSessionTextEnded(event);
    if (text) await post("MessagePart", { role: "assistant", text, sessionId });
    return;
  }
  if (event.type === "session.idle" || event.type === "session.error") {
    await setStatus("idle", sessionId);
    return;
  }
  if (event.type === "session.status") {
    const status = statusType(event);
    if (status === "busy" || status === "retry") {
      await setStatus("busy", sessionId);
      return;
    }
    if (status === "idle") {
      await setStatus("idle", sessionId);
    }
  }
}

// Do not await an unbounded stream inside the loader's setup call.
// Ignore the shared server: it inherits only the first terminal's identity.
function setup(ctx) {
  if (process.argv.includes("--service")) return;
  readTitleSession = ctx?.session?.get
    ? (sessionID) => ctx.session.get({ sessionID }) : null;
  nameSession = ctx?.session?.rename
    ? (sessionID, title) => ctx.session.rename({ sessionID, title }) : null;
  titleSessionContextById.clear();
  lastStatus = "idle";
  lastSessionId = null;
  const controller = new AbortController();
  const stream = ctx?.event?.subscribe?.({ signal: controller.signal });
  if (!stream || typeof stream[Symbol.asyncIterator] !== "function") return;
  const consume = async () => {
    for await (const event of stream) {
      if (controller.signal.aborted) break;
      try {
        await handleEvent(event);
      } catch {}
    }
  };
  void consume().catch(() => {});
  return () => controller.abort();
}
export default {
  id: "alera-agent-status",
  setup,
};
''';
