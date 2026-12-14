# Mobile workspace language navigation

The Runtime Host advertises `mobileWorkspaceLanguageNavigationV1` when it
implements this contract. Capability support alone does not authorize a
language server. A workspace and language must be approved locally on the
Host. The default is disabled.

## Local approval

Classic Settings > Editor > Mobile language navigation can review and approve
an installed provider for an exact registered workspace instance. The dialog
reuses the desktop executable resolver and the Host provider catalog. Review
shows the canonical workspace root, executable, optional Node entrypoint and
fixed provider arguments before confirmation. Revocation takes effect in the
running Host, cancels outstanding navigation and rejects queued results from
the former approval revision. No Host restart or manual JSON edit is required.

GPUI Settings > Editor > Language Intelligence > Mobile language navigation
manages the currently open, uniquely registered workspace. First configure
the installed desktop language server, then open the mobile approval panel
and review its canonical command. Mobile access is a separate approval;
enabling a desktop server alone does not grant mobile access. The panel reads
the same live Host approvals as Classic and can revoke a previously approved
server even if its desktop configuration is no longer enabled. Switch the
active workspace to manage another root. Unregistered or ambiguous roots
are refused. The narrow `settings --no-start mobile-language-approval`
CLI bridge uses bounded JSON on stdin and does not start a Runtime Host.

The local-only RPCs are `languageNavigation.local.snapshot`,
`languageNavigation.local.review`, and `languageNavigation.local.apply`.
They require the existing authenticated local connection, not mobile pairing.
Apply requires the reviewed workspace instance, canonical root, expected
approval revision, language, exact provider and explicit confirmation.
Interactive approvals persist in two bounded policy slots in the local Runtime
directory. The existing native OS credential store pins the selected slot and
its SHA-256 digest, using the canonical Runtime path as the profile identity.
Only a matching, validated slot is restored. The Host writes and verifies the
inactive slot before changing the credential seal. An empty policy is also
sealed, so a successfully persisted revocation stays revoked across restarts.
The first durable edit supersedes the optional startup-sealed policy; orphaned
slots without a seal do not reactivate it. A corrupt slot restores no approvals
and can be repaired by an explicit local review. No disk-only credential
fallback, portable settings or device synchronization is used. If the OS
credential store cannot be read, the Host starts with navigation disabled;
unlock the store and restart. A failed or unacknowledged write invalidates live
approval; it is not proof of a durable revocation. Reopen the Host and review
the recovered state before relying on revocation. The previous acknowledged
seal may still be present if the write failed. This protects the approval
against ordinary workspace file/configuration mutations, not arbitrary local
code execution under the same operating-system user.

### Optional startup-sealed policy

For an explicitly configured persistent startup approval, use a UTF-8 JSON file named
`mobile-language-navigation.json` in the Host runtime state directory. The
local operator reviews the exact workspace instance, canonical workspace root,
provider, and canonical installed executable. Example (replace all sample
paths and IDs):

```json
{
  "version": 1,
  "workspaces": [
    {
      "workspaceId": "workspace-id",
      "instanceId": "workspace-instance-id",
      "root": "C:\\Projects\\Demo",
      "servers": {
        "rust": {
          "provider_id": "rust.rust-analyzer",
          "executable": "C:\\Tools\\rust-analyzer.exe"
        }
      }
    }
  ]
}
```

Use the shared Native provider IDs and language IDs. npm providers must specify
the exact canonical Node executable and the reviewed `node_entrypoint` that
matches the installed package manifest. Arbitrary command-line arguments,
repository-local executable discovery, shell wrappers, and automatic downloads
are not accepted. Executables and entrypoints must be outside all registered
workspaces and the Runtime state directory.

To approve the file, supply its exact lowercase SHA-256 in the local Host
startup environment, under `ALERA_MOBILE_LANGUAGE_NAVIGATION_POLICY_SHA256`.
For example, an operator using PowerShell 7 can calculate the value with
`(Get-FileHash -Algorithm SHA256 -LiteralPath $policyPath).Hash.ToLowerInvariant()`
and set that environment variable in the same local launch environment used
for the Host. Restarting an existing Host without inheriting that environment
does not activate the approval. The Host does not take approval from the
phone, portable settings, a repository, or a changed file. Deleting or
changing the policy file disables its current approval until the exact
approved bytes are restored. To permanently revoke the approval, remove
the startup seal and restart the Host. Approving different bytes requires
a new local Host startup with their digest.

This is deliberately an opt-in for trusted local tool installations and
trusted workspace instances. A language server is a local process and is
not a general-purpose sandbox; some language servers can run project tooling
while indexing. Do not approve untrusted tools or workspaces. The local approval
UI is the recommended workflow; the startup seal is an optional initial policy.

## Requests

All three operations use the existing authenticated mobile RPC transport.
No operation accepts a command, executable, environment, absolute source
path, arbitrary URI, or configuration mutation.

* `mobile.workspaceLanguage.status`: `{"workspaceId":"workspace-id"}`.
  Returns the workspace ID and `enabledLanguages`, using the existing
  canonical language IDs. An older Host does not advertise the capability.
* `mobile.workspaceLanguage.navigate`: send a unique UUID request token,
  the registered workspace ID and an exact source query:

```json
{
  "workspaceId": "workspace-id",
  "requestToken": "7b6e4924-1c99-46ee-93b3-a48f07fb3f88",
  "query": {
    "relativePath": "src/main.rs",
    "expectedSha256": "sha256-of-the-last-acknowledged-disk-snapshot",
    "text": "fn main() {}",
    "caretUtf16": 3,
    "kind": "definition"
  }
}
```

  The supported kinds are `definition`, `references` and `implementation`.
  Send the complete current editor draft, even if unsaved, using a
  zero-based UTF-16 document offset. The expected digest must be 64 lowercase
  hexadecimal characters. The source is limited to 256 KiB.
* `mobile.workspaceLanguage.cancel`: `{"requestToken":"..."}` cancels only
  the calling connection's active request with that exact token.

The navigation reply echoes `workspaceId` and `requestToken`. It contains
`sourceSha256`, `locations` (workspace-relative path, zero-based line,
zero-based UTF-16 character and target SHA-256), `rejected` and `truncated`.
The response is limited to 200 locations and a 128 KiB combined path budget.
The client must reject stale source responses and verify the destination
snapshot digest before moving the cursor. A rejected or truncated response
must not be described as a complete project-wide search.

The Host uses the shared Rust LSP engine and filesystem freshness watcher.
It retains at most four client-owned workers, one outstanding request per
connection, with one retained session per worker. Idle sessions expire after
90 seconds; disconnect cancels active navigation and disposes the session.
Provider approval, workspace identity, path boundaries and freshness are
rechecked before results are delivered. Navigation does not save or alter
the draft or workspace file. An explicit local approval is required even
when the desktop UI previously used the same language server.
