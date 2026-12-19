# Reopening local Antigravity and Grok Agent tabs

When the original terminal process is gone, a saved local Agent tab can reopen the exact provider conversation instead of launching an empty instance. Attaching to a still-running terminal does not restart it. This applies to the shared Host path used by Classic and GPUI, not to Management ACP sessions or the provider's history picker.

- Antigravity needs a provider Hook which confirmed the original workspace and native transcript, plus the same local CLI configuration root at reopen. Alera uses the exact conversation ID; it does not pick the latest conversation or switch to an SSH-isolated account.
- Grok needs its native Hook ID and the matching local session file under the original Grok home and workspace. Alera preserves the verified Windows portable launcher and its independent home rather than substituting the Host account. It passes the full UUID to `--resume`, not a title or a flag that creates a new session.
- Alera keeps the saved tab and reports an unavailable session if its original identity or storage can no longer be confirmed. Late Grok events naming a different session cannot retarget an already verified Agent tab. For a separately tracked Grok conversation, open a new Agent tab. Pre-existing tabs without a verified checkpoint and custom launch modes are not automatically recovered. No prior prompt or pending bootstrap is replayed. Explicit tab deletion is unchanged.

The Host does not export or reconstruct provider history. The provider CLI reads its own local files when reopening the original session.
