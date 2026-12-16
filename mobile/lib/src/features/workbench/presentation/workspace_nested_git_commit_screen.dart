import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:flutter/material.dart';

/// Commit review for exactly one nested Git root. Never uses the workspace-root
/// commit API; a stale or uncertain result requires an explicit fresh review.
class WorkspaceNestedGitCommitScreen extends StatefulWidget {
  const WorkspaceNestedGitCommitScreen({
    super.key,
    required this.scope,
    required this.client,
    required this.isCurrent,
  });
  final MobileNestedGitScope scope;
  final MobileRuntimeClient client;
  final bool Function() isCurrent;

  @override
  State<WorkspaceNestedGitCommitScreen> createState() =>
      _WorkspaceNestedGitCommitScreenState();
}

class _WorkspaceNestedGitCommitScreenState
    extends State<WorkspaceNestedGitCommitScreen> {
  final _message = TextEditingController();
  MobileNestedGitCommitPreview? _preview;
  bool _busy = false;
  bool _awaitingInteraction = false;
  bool _submitted = false;
  bool _retired = false;
  String? _notice;
  String? _committedId;
  String? _commit;
  Timer? _guard;
  int _epoch = 0;
  bool get _current => mounted && !_retired && widget.isCurrent();
  bool get _canCommit =>
      _current &&
      !_busy &&
      !_submitted &&
      _preview?.paths.isNotEmpty == true &&
      _message.text.trim().isNotEmpty &&
      utf8.encode(_message.text.trim()).length <= 64 * 1024 &&
      !_message.text.contains('\u0000');

  @override
  void initState() {
    super.initState();
    _guard = Timer.periodic(
      const Duration(milliseconds: 400),
      (_) => _checkScope(),
    );
    unawaited(_load());
  }

  void _checkScope() {
    if (!mounted || _retired || widget.isCurrent()) return;
    setState(() {
      _retired = true;
      _epoch++;
      _preview = null;
      _busy = false;
      _awaitingInteraction = false;
      _notice = _submitted
          ? 'Commit result unconfirmed. Check the original nested repository.'
          : 'Host or repository changed. Return to Source Control.';
    });
    _guard?.cancel();
  }

  @override
  void dispose() {
    _guard?.cancel();
    _message.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    if (!_current || _busy || _submitted) return;
    final epoch = ++_epoch;
    setState(() {
      _busy = true;
      _preview = null;
      _notice = null;
    });
    try {
      final preview = await widget.client.loadNestedGitCommitPreview(
        widget.scope,
      );
      if (!_current || epoch != _epoch) return;
      if (!identical(preview.scope, widget.scope)) {
        throw const FormatException('Unexpected commit scope');
      }
      setState(() => _preview = preview);
    } on Object {
      if (_current && epoch == _epoch) {
        setState(
          () => _notice = 'Cannot review staged changes. Refresh the selected repository or use desktop Git.',
        );
      }
    } finally {
      if (mounted && epoch == _epoch) {
        setState(() {
          _busy = false;
          _awaitingInteraction = false;
        });
      }
    }
  }

  Future<void> _patch(MobileNestedGitCommitPreview preview, String path) async {
    if (!_current || _busy || _submitted || !identical(preview, _preview)) {
      return;
    }
    setState(() => _busy = true);
    final epoch = _epoch;
    try {
      final patch = await widget.client.loadNestedGitCommitPatch(preview, path);
      if (!_current || epoch != _epoch || !identical(preview, _preview)) return;
      if (patch.relativePath != path ||
          patch.area != 'staged' ||
          patch.fullContext) {
        throw const FormatException('Unexpected staged patch');
      }
      if (!mounted) return;
      setState(() => _awaitingInteraction = true);
      await Navigator.of(context).push<void>(
        MaterialPageRoute(
          builder: (_) => _ReviewedNestedPatch(
            preview: preview,
            patch: patch,
            isCurrent: () => _current && identical(preview, _preview),
          ),
        ),
      );
    } on Object {
      if (_current && epoch == _epoch) {
        setState(() {
          _preview = null;
          _notice = 'Staged review changed. Refresh before committing.';
        });
      }
    } finally {
      if (mounted && epoch == _epoch) {
        setState(() {
          _busy = false;
          _awaitingInteraction = false;
        });
      }
    }
  }

  Future<void> _confirm() async {
    final preview = _preview;
    final message = _message.text.trim();
    if (!_canCommit || preview == null) return;
    setState(() {
      _busy = true;
      _awaitingInteraction = true;
    });
    final epoch = _epoch;
    var attempted = false;
    try {
      final approved = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: const MobileText('Commit nested staged changes?'),
          content: SingleChildScrollView(
            child: Text(
              mobileText(
                context,
                '/{root}\nBranch: {branch}\n{count} staged files\n\n{message}\n\nOnly the reviewed staged tree will be committed. Unstaged changes stay on disk. No push.',
                {
                  'root': preview.scope.gitRoot,
                  'branch': preview.branch,
                  'count': preview.paths.length,
                  'message': message,
                },
              ),
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: const MobileText('Commit'),
            ),
          ],
        ),
      );
      if (!_current ||
          epoch != _epoch ||
          approved != true ||
          !identical(preview, _preview) ||
          _message.text.trim() != message) {
        return;
      }
      attempted = true;
      setState(() {
        _submitted = true;
        _awaitingInteraction = false;
        _notice = 'Committing the reviewed tree…';
      });
      final oid = await widget.client.commitNestedGit(preview, message);
      if (!_current || epoch != _epoch) return;
      if (!RegExp(r'^[0-9a-f]{40}$').hasMatch(oid) || oid == preview.headOid) {
        throw const FormatException('Unexpected commit receipt');
      }
      setState(() {
        _commit = oid;
        _preview = null;
        _committedId = oid.substring(0, 12);
        _notice = 'Committed {id}';
      });
    } on Object {
      if (_current && epoch == _epoch) {
        setState(() {
          _preview = null;
          _notice = attempted
              ? 'Commit not confirmed. Check the nested repository before retrying.'
              : 'Commit review unavailable. Refresh before trying again.';
        });
      }
    } finally {
      if (mounted && epoch == _epoch) {
        setState(() {
          _busy = false;
          _awaitingInteraction = false;
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final preview = _preview;
    return Scaffold(
      appBar: AppBar(
        title: const MobileText('Commit nested repository'),
        actions: [
          IconButton(
            tooltip: mobileText(context, 'Refresh staged review'),
            onPressed: _current && !_busy && !_submitted ? _load : null,
            icon: const Icon(Icons.refresh),
          ),
        ],
      ),
      body: SafeArea(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (_busy && !_awaitingInteraction) const LinearProgressIndicator(),
            Expanded(
              child: ListView(
                padding: const EdgeInsets.all(16),
                children: [
                  Text(
                    '/${widget.scope.gitRoot}',
                    style: Theme.of(context).textTheme.titleMedium,
                  ),
                  Text(
                    widget.scope.branch ??
                        mobileText(context, 'No local branch'),
                  ),
                  const SizedBox(height: 12),
                  const MobileText(
                    'Commit only the reviewed staged tree. Uses the Host Git identity; no push or CLI hooks. Configured signing requires desktop Git.',
                  ),
                  const SizedBox(height: 12),
                  if (preview != null) ...[
                    Text(
                      mobileText(context, '{count} staged files', {
                        'count': preview.paths.length,
                      }),
                      style: Theme.of(context).textTheme.titleSmall,
                    ),
                    for (final path in preview.paths)
                      ListTile(
                        key: ValueKey('nested-commit-path-$path'),
                        dense: true,
                        title: Text(
                          path,
                          maxLines: 2,
                          overflow: TextOverflow.ellipsis,
                        ),
                        leading: const Icon(Icons.difference_outlined),
                        trailing: const Icon(Icons.chevron_right),
                        onTap: _current && !_busy && !_submitted
                            ? () => _patch(preview, path)
                            : null,
                      ),
                    if (preview.paths.isEmpty)
                      const MobileText('No staged changes to commit.'),
                    const SizedBox(height: 8),
                    TextField(
                      key: const ValueKey('nested-commit-message'),
                      controller: _message,
                      enabled: _current && !_busy && !_submitted,
                      minLines: 2,
                      maxLines: 6,
                      decoration: InputDecoration(
                        labelText: mobileText(context, 'Commit message'),
                        border: const OutlineInputBorder(),
                      ),
                      onChanged: (_) => setState(() {}),
                    ),
                  ],
                ],
              ),
            ),
            Padding(
              padding: const EdgeInsets.all(12),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  if (_notice != null)
                    Padding(
                      padding: const EdgeInsets.only(bottom: 8),
                      child: MobileText(_notice!, values: {'id': _committedId}),
                    ),
                  if (_submitted || _retired)
                    FilledButton(
                      onPressed: _busy
                          ? null
                          : () => Navigator.of(context).pop(_commit != null),
                      child: const MobileText('Done'),
                    )
                  else
                    FilledButton.icon(
                      key: const ValueKey('nested-commit-confirm'),
                      onPressed: _canCommit ? _confirm : null,
                      icon: const Icon(Icons.check),
                      label: const MobileText('Review and commit'),
                    ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _ReviewedNestedPatch extends StatefulWidget {
  const _ReviewedNestedPatch({
    required this.preview,
    required this.patch,
    required this.isCurrent,
  });
  final MobileNestedGitCommitPreview preview;
  final MobileWorkspaceFileDiff patch;
  final bool Function() isCurrent;
  @override
  State<_ReviewedNestedPatch> createState() => _ReviewedNestedPatchState();
}

class _ReviewedNestedPatchState extends State<_ReviewedNestedPatch> {
  Timer? _guard;
  bool _retired = false;
  @override
  void initState() {
    super.initState();
    _guard = Timer.periodic(const Duration(milliseconds: 400), (_) {
      if (mounted && !_retired && !widget.isCurrent()) {
        setState(() => _retired = true);
        _guard?.cancel();
      }
    });
  }

  @override
  void dispose() {
    _guard?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(
      title: Text(widget.patch.relativePath, overflow: TextOverflow.ellipsis),
    ),
    body: SafeArea(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.all(12),
            child: Text(
              mobileText(context, '/{root} · Reviewed staged patch', {
                'root': widget.preview.scope.gitRoot,
              }),
            ),
          ),
          Expanded(
            child: _retired || !widget.isCurrent()
                ? const Center(child: MobileText('Repository scope changed.'))
                : MobileGitPatchView(
                    patch: widget.patch.patch,
                    truncated: widget.patch.truncated,
                  ),
          ),
        ],
      ),
    ),
  );
}
