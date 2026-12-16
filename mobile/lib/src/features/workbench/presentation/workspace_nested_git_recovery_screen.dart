import 'dart:async';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_nested_git_conflict_editor.dart';
import 'package:flutter/material.dart';

class WorkspaceNestedGitRecoveryScreen extends StatefulWidget {
  const WorkspaceNestedGitRecoveryScreen({
    super.key,
    required this.anchor,
    required this.client,
    required this.isCurrent,
    this.allowWrites = true,
  });
  final MobileNestedGitHistoryPage anchor;
  final MobileRuntimeClient client;
  final bool Function() isCurrent;
  final bool allowWrites;

  @override
  State<WorkspaceNestedGitRecoveryScreen> createState() =>
      _WorkspaceNestedGitRecoveryScreenState();
}

class _WorkspaceNestedGitRecoveryScreenState
    extends State<WorkspaceNestedGitRecoveryScreen> {
  MobileNestedRecoveryState? _state;
  Timer? _guard;
  bool _retired = false, _busy = false, _applying = false, _interacting = false;
  String? _error, _notice;
  bool get _current => mounted && !_retired && widget.isCurrent();
  bool get _writable =>
      _current && !_busy && !_interacting && widget.allowWrites;

  @override
  void initState() {
    super.initState();
    _guard = Timer.periodic(const Duration(milliseconds: 400), (_) {
      if (!mounted || _retired || widget.isCurrent()) return;
      setState(() {
        _retired = true;
        _state = null;
        _busy = false;
        _interacting = false;
        _applying = false;
      });
      _guard?.cancel();
    });
    unawaited(_load(initial: true));
  }

  @override
  void dispose() {
    _guard?.cancel();
    super.dispose();
  }

  Future<void> _load({
    bool initial = false,
    String? expectedHead,
    String? notice,
  }) async {
    if (!_current || _busy || _interacting) return;
    setState(() {
      _busy = true;
      _state = null;
      _error = null;
      _notice = notice;
    });
    try {
      final original = widget.anchor.scope;
      final scope = initial
          ? original
          : await widget.client.loadNestedGitScope(
              original.workspaceId,
              original.gitRoot,
            );
      if (!_current) return;
      if (scope.workspaceId != original.workspaceId ||
          scope.gitRoot != original.gitRoot ||
          scope.branch != original.branch ||
          scope.detachedHead ||
          scope.localBranches?.headOid == null ||
          (expectedHead != null &&
              scope.localBranches?.headOid != expectedHead)) {
        throw const FormatException('Recovery scope or HEAD changed.');
      }
      final anchor = initial
          ? widget.anchor
          : await widget.client.loadNestedGitHistory(scope);
      if (!_current) return;
      if (!identical(anchor.scope, scope) || anchor.offset != 0) {
        throw const FormatException('Recovery history differs.');
      }
      final state = await widget.client.loadNestedGitRecovery(anchor);
      if (!_current) return;
      if (!identical(state.anchor, anchor)) {
        throw const FormatException('Recovery state differs.');
      }
      setState(() => _state = state);
    } on Object {
      if (_current) {
        setState(() {
          _notice = null;
          _error = expectedHead == null
              ? 'Cannot verify existing Git operation. Refresh or use desktop.'
              : 'Operation receipt received, but current Git state could not be verified. Refresh.';
        });
      }
    } finally {
      if (_current) setState(() => _busy = false);
    }
  }

  String _label(String operation) => switch (operation) {
    'merge' => 'Merge',
    'cherryPick' => 'Cherry-pick',
    'revert' => 'Revert',
    'clean' => 'No operation in progress',
    _ => 'Unsupported Git operation',
  };

  Future<void> _edit(
    MobileNestedRecoveryState state,
    MobileNestedRecoveryConflict conflict,
  ) async {
    if (!_writable || !identical(state, _state) || !conflict.editable) return;
    setState(() => _interacting = true);
    String? text;
    try {
      text = await showNestedGitConflictEditor(
        context,
        path: conflict.path,
        initial: conflict.working!,
        base: conflict.base,
        ours: conflict.ours,
        theirs: conflict.theirs,
      );
    } finally {
      if (_current) setState(() => _interacting = false);
    }
    if (!_writable || !identical(state, _state) || text == null) return;
    final selection = MobileNestedRecoverySelection.resolve(
      state,
      conflict,
      MobileNestedConflictChoice.manual,
      content: text,
    );
    if (selection != null) await _mutate(selection);
  }

  Future<void> _continue(MobileNestedRecoveryState state) async {
    if (!_writable ||
        !identical(state, _state) ||
        !state.snapshot.canContinue) {
      return;
    }
    var message = state.snapshot.message;
    setState(() => _interacting = true);
    String? selected;
    try {
      selected = await showDialog<String>(
        context: context,
        builder: (context) => StatefulBuilder(
          builder: (context, setDialogState) => AlertDialog(
            scrollable: true,
            title: const MobileText('Commit message'),
            content: TextFormField(
              key: const ValueKey('nested-recovery-message'),
              initialValue: message,
              minLines: 3,
              maxLines: 6,
              decoration: const InputDecoration(border: OutlineInputBorder()),
              onChanged: (value) => setDialogState(() => message = value),
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(context),
                child: const MobileText('Cancel'),
              ),
              FilledButton(
                key: const ValueKey('nested-recovery-review-continue'),
                onPressed:
                    MobileNestedRecoverySelection.continueOperation(
                          state,
                          message,
                        ) !=
                        null
                    ? () => Navigator.pop(context, message)
                    : null,
                child: const MobileText('Review'),
              ),
            ],
          ),
        ),
      );
    } finally {
      if (_current) setState(() => _interacting = false);
    }
    if (!_writable || !identical(state, _state) || selected == null) return;
    final selection = MobileNestedRecoverySelection.continueOperation(
      state,
      selected,
    );
    if (selection != null) await _mutate(selection);
  }

  Future<void> _mutate(MobileNestedRecoverySelection selection) async {
    final state = selection.state;
    if (!_writable || !identical(state, _state)) return;
    setState(() {
      _busy = true;
      _notice = null;
      _error = null;
    });
    MobileNestedRecoveryReceipt? receipt;
    var attempted = false;
    try {
      final review = await widget.client.reviewNestedGitRecovery(selection);
      if (!_current || !identical(state, _state)) return;
      if (!identical(review.selection, selection)) {
        throw const FormatException('Recovery review differs.');
      }
      final abort = selection.action == MobileNestedRecoveryAction.abort;
      final resolve = selection.action == MobileNestedRecoveryAction.resolve;
      String title(BuildContext context) => resolve
          ? mobileText(context, 'Resolve and stage file?')
          : abort
          ? mobileText(context, 'Abort {operation}?', {
              'operation': mobileText(
                context,
                _label(state.snapshot.operation),
              ),
            })
          : mobileText(context, 'Continue {operation}?', {
              'operation': mobileText(
                context,
                _label(state.snapshot.operation),
              ),
            });
      if (!mounted) return;
      setState(() => _interacting = true);
      final confirmed = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: Text(title(context)),
          scrollable: true,
          content: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text('/${state.anchor.scope.gitRoot}'),
              Text(
                mobileText(context, 'Branch: {name}', {
                  'name': state.anchor.scope.branch,
                }),
              ),
              const MobileText('Current HEAD'),
              SelectableText(state.anchor.scope.localBranches!.headOid!),
              if (state.snapshot.targetOid != null) ...[
                const MobileText('Operation target'),
                SelectableText(state.snapshot.targetOid!),
              ],
              const SizedBox(height: 8),
              if (resolve) ...[
                Text(selection.conflict!.path),
                const MobileText(
                  'Stage exactly this full-file result. Other conflicts are preserved.',
                ),
                SelectableText(
                  selection.plan['content'] as String,
                  style: const TextStyle(fontFamily: 'monospace'),
                ),
              ] else if (abort) ...[
                const MobileText(
                  'Git abort discards in-progress integration changes. The reviewed files below may be reverted. No hard reset is used.',
                ),
                for (final path in state.snapshot.paths) Text(path),
              ] else ...[
                const MobileText('Create a commit from the resolved index.'),
                SelectableText(selection.message!),
                for (final path in state.snapshot.paths) Text(path),
              ],
            ],
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              key: const ValueKey('nested-recovery-confirm'),
              style: abort
                  ? FilledButton.styleFrom(
                      backgroundColor: Theme.of(context).colorScheme.error,
                      foregroundColor: Theme.of(context).colorScheme.onError,
                    )
                  : null,
              onPressed: () => Navigator.pop(context, true),
              child: Text(
                resolve
                    ? mobileText(context, 'Stage')
                    : abort
                    ? mobileText(context, 'Abort')
                    : mobileText(context, 'Continue'),
              ),
            ),
          ],
        ),
      );
      if (!_current || !identical(state, _state) || confirmed != true) return;
      attempted = true;
      setState(() {
        _applying = true;
        _interacting = false;
      });
      receipt = await widget.client.applyNestedGitRecovery(review);
      if (!_current) return;
    } on Object {
      if (_current) {
        setState(() {
          _state = null;
          _error = attempted
              ? 'Recovery result unconfirmed. Refresh and inspect Git state before retrying.'
              : 'Recovery review changed or is unavailable. Refresh before retrying.';
        });
      }
    } finally {
      if (_current) {
        setState(() {
          _busy = false;
          _applying = false;
          _interacting = false;
        });
      }
    }
    if (receipt != null && _current) {
      final notice = switch (selection.action) {
        MobileNestedRecoveryAction.resolve => 'Conflict resolved and staged.',
        MobileNestedRecoveryAction.continueOperation => 'Operation completed.',
        MobileNestedRecoveryAction.abort => 'Operation aborted.',
      };
      await _load(expectedHead: receipt.headOid, notice: notice);
    }
  }

  @override
  Widget build(BuildContext context) {
    final state = _state;
    final snapshot = state?.snapshot;
    return PopScope(
      canPop: !_applying,
      child: Scaffold(
        appBar: AppBar(
          title: const MobileText('Git recovery'),
          actions: [
            IconButton(
              key: const ValueKey('nested-recovery-refresh'),
              tooltip: mobileText(context, 'Refresh recovery state'),
              onPressed: _current && !_busy && !_interacting ? _load : null,
              icon: const Icon(Icons.refresh),
            ),
          ],
        ),
        body: SafeArea(
          child: !_current
              ? const Center(
                  child: MobileText(
                    'Repository scope changed. Return to Source Control.',
                  ),
                )
              : _error != null
              ? Center(
                  child: Padding(
                    padding: const EdgeInsets.all(16),
                    child: MobileText(_error!),
                  ),
                )
              : state == null || snapshot == null
              ? const Center(child: CircularProgressIndicator())
              : Column(
                  children: [
                    if (_busy && !_interacting) const LinearProgressIndicator(),
                    if (_notice != null)
                      Padding(
                        padding: const EdgeInsets.all(8),
                        child: MobileText(_notice!),
                      ),
                    Expanded(
                      child: ListView(
                        padding: const EdgeInsets.all(12),
                        children: [
                          Text('/${state.anchor.scope.gitRoot}'),
                          MobileText(
                            _label(snapshot.operation),
                            style: Theme.of(context).textTheme.titleLarge,
                          ),
                          if (snapshot.active) ...[
                            Text(
                              mobileText(
                                context,
                                '{count} unresolved conflicts',
                                {'count': snapshot.conflicts.length},
                              ),
                            ),
                            if (!widget.allowWrites)
                              const MobileText(
                                'Refresh Source Control before changing this repository.',
                              ),
                            for (final conflict in snapshot.conflicts)
                              Card(
                                child: Padding(
                                  padding: const EdgeInsets.all(8),
                                  child: Column(
                                    crossAxisAlignment:
                                        CrossAxisAlignment.start,
                                    children: [
                                      Text(
                                        conflict.path,
                                        style: Theme.of(context)
                                            .textTheme
                                            .titleMedium,
                                      ),
                                      if (!conflict.editable)
                                        const MobileText(
                                          'Complex or non-text conflict. Resolve on desktop.',
                                        )
                                      else ...[
                                        Wrap(
                                          spacing: 8,
                                          children: [
                                            for (final choice in const [
                                              MobileNestedConflictChoice.ours,
                                              MobileNestedConflictChoice.theirs,
                                            ])
                                              OutlinedButton(
                                                key: ValueKey(
                                                  'nested-recovery-${choice.name}-${conflict.path}',
                                                ),
                                                onPressed: _writable
                                                    ? () {
                                                        final selection =
                                                            MobileNestedRecoverySelection.resolve(
                                                              state,
                                                              conflict,
                                                              choice,
                                                            );
                                                        if (selection != null) {
                                                          unawaited(
                                                            _mutate(selection),
                                                          );
                                                        }
                                                      }
                                                    : null,
                                                child: Text(
                                                  choice ==
                                                          MobileNestedConflictChoice
                                                              .ours
                                                      ? mobileText(
                                                          context,
                                                          'Keep ours',
                                                        )
                                                      : mobileText(
                                                          context,
                                                          'Take theirs',
                                                        ),
                                                ),
                                              ),
                                          ],
                                        ),
                                        OutlinedButton.icon(
                                          key: ValueKey(
                                            'nested-recovery-edit-${conflict.path}',
                                          ),
                                          onPressed: _writable
                                              ? () => _edit(state, conflict)
                                              : null,
                                          icon: const Icon(Icons.edit_outlined),
                                          label: const MobileText(
                                            'Edit working result',
                                          ),
                                        ),
                                      ],
                                    ],
                                  ),
                                ),
                              ),
                            const SizedBox(height: 8),
                            if (!snapshot.canContinue)
                              const MobileText(
                                'Resolve conflicts and stage all changes before continuing.',
                              ),
                            FilledButton.icon(
                              key: const ValueKey('nested-recovery-continue'),
                              onPressed: _writable && snapshot.canContinue
                                  ? () => _continue(state)
                                  : null,
                              icon: const Icon(Icons.play_arrow),
                              label: const MobileText('Continue operation'),
                            ),
                            if (!snapshot.canAbort)
                              const MobileText(
                                'Abort cannot be safely reviewed on mobile. Use desktop.',
                              ),
                            OutlinedButton.icon(
                              key: const ValueKey('nested-recovery-abort'),
                              onPressed: _writable && snapshot.canAbort
                                  ? () {
                                      final selection =
                                          MobileNestedRecoverySelection.abort(
                                            state,
                                          );
                                      if (selection != null) {
                                        unawaited(_mutate(selection));
                                      }
                                    }
                                  : null,
                              icon: const Icon(Icons.cancel_outlined),
                              label: const MobileText('Abort operation'),
                            ),
                            if (snapshot.paths.isNotEmpty) ...[
                              const Divider(),
                              const MobileText('Reviewed changed files'),
                              for (final path in snapshot.paths) Text(path),
                            ],
                          ] else if (snapshot.operation == 'unsupported')
                            const MobileText(
                              'Multi-step or unsupported operation. Use desktop recovery.',
                            ),
                        ],
                      ),
                    ),
                  ],
                ),
        ),
      ),
    );
  }
}
