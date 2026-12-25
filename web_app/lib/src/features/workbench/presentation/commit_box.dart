import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/workspace_git_actions.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Writes a message and commits the staged files.
class const CommitBox({
  super.key,
  required final String runtimeId,
  required final String workspaceId,
  required final bool busy,
  required final Set<String> staged,
  required final Future<void> Function(
    Future<void> Function(WorkspaceGitActions git) action,
  )
  run,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<CommitBox> createState() => _CommitBoxState();
}

class _CommitBoxState extends ConsumerState<CommitBox> {
  late final _provider = commitMessageProvider(
    widget.runtimeId,
    widget.workspaceId,
  );
  late final _message = TextEditingController(text: ref.read(_provider));

  @override
  void dispose() {
    _message.dispose();
    super.dispose();
  }

  Future<void> _write() => widget.run((git) async {
    final message = await git.writeMessage(shown: widget.staged);
    if (mounted) ref.read(_provider.notifier).write(message);
  });

  Future<void> _commit() => widget.run((git) async {
    final message = _message.text.trim();
    await git.commit(message, shown: widget.staged);
    // A message typed for the next commit in the meantime stays.
    if (mounted && _message.text.trim() == message) {
      ref.read(_provider.notifier).write('');
    }
  });

  @override
  Widget build(BuildContext context) {
    ref.listen(_provider, (_, message) {
      if (message != _message.text) _message.text = message;
    });
    final count = widget.staged.length;
    final ready = !widget.busy && count > 0;
    final hasMessage = ref.watch(_provider).trim().isNotEmpty;
    return Padding(
      padding: const EdgeInsets.all(AleraTokens.space8),
      child: Column(
        crossAxisAlignment: .stretch,
        spacing: AleraTokens.space8,
        children: [
          TextField(
            controller: _message,
            minLines: 1,
            maxLines: 5,
            onChanged: ref.read(_provider.notifier).write,
            decoration: InputDecoration(
              hintText: 'Commit message',
              suffixIcon: IconButton(
                tooltip: 'Write Message With AI',
                // It replaces the text, so only offer it for an empty box.
                onPressed: ready && !hasMessage
                    ? () => unawaited(_write())
                    : null,
                icon: const Icon(
                  LucideIcons.sparkles,
                  size: AleraTokens.space16,
                ),
              ),
            ),
          ),
          FilledButton(
            onPressed: ready && hasMessage ? () => unawaited(_commit()) : null,
            child: Text(
              count == 0
                  ? 'Stage Files to Commit'
                  : count == 1
                  ? 'Commit 1 File'
                  : 'Commit $count Files',
            ),
          ),
        ],
      ),
    );
  }
}
