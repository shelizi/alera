import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_integration.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_viewer_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// One explicit review route serves branch integration, commit replay and
/// merge recovery. It never retries a mutation whose response was lost.
class WorkspaceGitIntegrationScreen extends ConsumerStatefulWidget {
  const WorkspaceGitIntegrationScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
    this.target,
  });
  final String hostId;
  final String workspaceId;
  final MobileGitIntegrationTarget? target;

  @override
  ConsumerState<WorkspaceGitIntegrationScreen> createState() =>
      _WorkspaceGitIntegrationScreenState();
}

class _WorkspaceGitIntegrationScreenState
    extends ConsumerState<WorkspaceGitIntegrationScreen> {
  MobileRuntimeClient? _connection;
  MobileGitIntegrationState? _state;
  bool _loading = true;
  bool _mutating = false;
  bool _started = false;
  String? _notice;
  int? _mainline;
  MobileGitResetMode _resetMode = MobileGitResetMode.soft;
  String _previewTab = 'Working';
  final _message = TextEditingController();

  bool get _busy => _loading || _mutating;
  bool _current(MobileRuntimeClient client) =>
      mounted &&
      identical(
        ref.read(hostConnectionControllerProvider(widget.hostId)).value,
        client,
      );

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void dispose() {
    _message.dispose();
    super.dispose();
  }

  Future<void> _load({String? path}) async {
    if (!mounted || _mutating) return;
    setState(() {
      _loading = true;
      _notice = null;
      if (path == null) _state = null;
    });
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      if (!_current(client) || !client.supportsWorkspaceGitIntegrate) {
        throw StateError('Git integration unavailable');
      }
      final observed = await client.loadWorkspaceGitIntegration(
        widget.workspaceId,
        relativePath: path,
      );
      if (!_current(client) ||
          observed.workspaceId != widget.workspaceId ||
          (path != null && observed.preview?.path != path)) {
        throw StateError('Workspace changed');
      }
      setState(() {
        _connection = client;
        _state = observed;
        _previewTab = 'Working';
      });
    } on Object {
      if (mounted) {
        setState(() {
          _state = null;
          _notice = path == null
              ? 'Could not verify Git state. Refresh before retrying.'
              : 'Conflict preview unavailable. Refresh or resolve this file in Terminal or on desktop.';
        });
      }
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  Future<void> _run(
    MobileGitIntegrationAction action,
    Map<String, Object?> extra,
  ) async {
    final state = _state;
    final client = _connection;
    if (_busy || client == null || state == null || !_current(client)) return;
    setState(() {
      _mutating = true;
      _notice = null;
    });
    try {
      final result = await client.integrateWorkspaceGit(state, action, extra);
      if (!_current(client) ||
          !state.sameWorkspace(result) ||
          result.action != action.name) {
        throw StateError('Receipt not confirmed');
      }
      setState(() {
        _state = result;
        if (const {
          MobileGitIntegrationAction.merge,
          MobileGitIntegrationAction.rebase,
          MobileGitIntegrationAction.cherryPick,
          MobileGitIntegrationAction.revert,
          MobileGitIntegrationAction.mergeCommit,
          MobileGitIntegrationAction.rebaseCommit,
          MobileGitIntegrationAction.reset,
          MobileGitIntegrationAction.dropCommit,
        }.contains(action)) {
          _started = true;
        }
        _notice = switch (result.outcome) {
          'conflict' =>
            'Merge has conflicts. Review each file before finishing.',
          'aborted' => 'Conflicts occurred. Git restored the original branch and worktree.',
          'completed' => switch (action) {
            MobileGitIntegrationAction.resolve => 'File resolved and staged.',
            MobileGitIntegrationAction.abortMerge => 'Merge aborted.',
            MobileGitIntegrationAction.finishMerge => 'Merge commit created.',
            _ => 'Git operation completed.',
          },
          _ => 'Git operation not confirmed. Refresh and inspect the current state.',
        };
        if (result.outcome == 'unconfirmed') _state = null;
      });
    } on Object {
      if (mounted) {
        setState(() {
          _state = null;
          _started = true;
          _notice = 'Git operation not confirmed. Refresh and inspect the current state before retrying.';
        });
      }
    } finally {
      if (mounted) setState(() => _mutating = false);
    }
  }

  Future<void> _confirm(
    MobileGitIntegrationAction action,
    Map<String, Object?> extra, {
    required String Function(BuildContext) title,
    required String Function(BuildContext) description,
    required String label,
  }) async {
    if (_busy || _state == null) return;
    final observed = _state;
    final ok = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(title(context)),
        scrollable: true,
        content: Text(description(context)),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const MobileText('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: MobileText(label),
          ),
        ],
      ),
    );
    if (!mounted || ok != true || !identical(observed, _state)) return;
    await _run(action, extra);
  }

  String _label(MobileGitIntegrationAction action) => switch (action) {
    MobileGitIntegrationAction.merge => 'Merge',
    MobileGitIntegrationAction.rebase => 'Rebase',
    MobileGitIntegrationAction.cherryPick => 'Cherry-pick',
    MobileGitIntegrationAction.revert => 'Revert',
    MobileGitIntegrationAction.mergeCommit => 'Merge commit',
    MobileGitIntegrationAction.rebaseCommit => 'Rebase onto commit',
    MobileGitIntegrationAction.reset => 'Reset',
    MobileGitIntegrationAction.dropCommit => 'Drop commit',
    _ => 'Git integration',
  };

  bool _canStart(
    MobileGitIntegrationTarget target,
    MobileGitIntegrationSnapshot? snapshot,
  ) {
    if (snapshot == null || snapshot.state != 'clean' || _busy || _started) {
      return false;
    }
    if (target.action == MobileGitIntegrationAction.reset) {
      return _resetMode != MobileGitResetMode.hard || snapshot.clean;
    }
    return snapshot.clean;
  }

  String _resetDescription(MobileGitResetMode mode) => switch (mode) {
    MobileGitResetMode.soft => 'Move HEAD only. Keep the index and working files unchanged; removed commits become staged changes.',
    MobileGitResetMode.mixed => 'Move HEAD and reset the index. Keep working files unchanged; removed changes become unstaged or untracked.',
    MobileGitResetMode.hard => 'Move HEAD, reset the index and replace tracked working files. Requires a clean worktree. Local commit history will change.',
  };

  Future<void> _start(MobileGitIntegrationTarget target) async {
    final state = _state;
    if (state == null || !_canStart(target, state.snapshot)) return;
    final label = _label(target.action);
    final reset = target.action == MobileGitIntegrationAction.reset;
    final extra = target.payload(
      mainline: _mainline,
      resetMode: reset ? _resetMode : null,
    );
    await _confirm(
      target.action,
      extra,
      title: (context) => reset
          ? mobileText(context, 'Reset {branch} ({mode})?', {
              'branch': state.snapshot.branch,
              'mode': _resetMode.name,
            })
          : mobileText(context, '{action} into {branch}?', {
              'action': mobileText(context, label),
              'branch': state.snapshot.branch,
            }),
      description: (context) => switch (target.action) {
        MobileGitIntegrationAction.reset => mobileText(
          context,
          '{description}\n\nTarget: {oid}\n\nNo remote push is performed.',
          {
            'description': mobileText(context, _resetDescription(_resetMode)),
            'oid': target.oid,
          },
        ),
        MobileGitIntegrationAction.dropCommit => mobileText(
          context,
          'Remove this commit and replay its descendants on the current branch. Local commit IDs may change. Only linear, non-root history is supported.\n\nTarget: {oid}',
          {'oid': target.oid},
        ),
        MobileGitIntegrationAction.mergeCommit => mobileText(
          context,
          'Merge the selected immutable commit into the current branch. Conflicts remain for review.',
        ),
        MobileGitIntegrationAction.rebaseCommit => mobileText(
          context,
          'Replay the current branch onto this exact commit. Commit IDs may change. Conflicts abort the rebase.',
        ),
        MobileGitIntegrationAction.merge => mobileText(
          context,
          'Merge the reviewed branch tip into the current branch. Conflicts will remain for review.',
        ),
        MobileGitIntegrationAction.rebase => mobileText(
          context,
          'Replay current branch commits onto the reviewed target. Commit IDs may change. Conflicts abort the rebase.',
        ),
        MobileGitIntegrationAction.revert => mobileText(
          context,
          'Create a new commit reversing the reviewed changes without rewriting history. Conflicts abort the revert.',
        ),
        _ => mobileText(
          context,
          'Apply the reviewed commit to the current branch. Conflicts abort the cherry-pick.',
        ),
      },
      label: reset && _resetMode == MobileGitResetMode.hard
          ? 'Hard reset'
          : label,
    );
  }

  Future<void> _resolve(MobileGitConflictPreview preview, String choice) async {
    final label = switch (choice) {
      'ours' => 'Use current',
      'theirs' => 'Use incoming',
      _ => 'Stage edited file',
    };
    await _confirm(
      MobileGitIntegrationAction.resolve,
      {
        'relativePath': preview.path,
        'choice': choice,
        'workingDigest': preview.workingDigest,
      },
      title: (context) => mobileText(context, '{action}?', {
        'action': mobileText(context, label),
      }),
      description: (context) => choice == 'manual'
          ? mobileText(
              context,
              'Mark the reviewed working file as resolved and stage its current contents.',
            )
          : mobileText(
              context,
              'Replace the working file with the selected version (or remove it if that version deleted it), and stage the result.',
            ),
      label: label,
    );
  }

  Future<void> _edit(MobileGitConflictPreview preview) async {
    if (_busy || preview.working == null) return;
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => WorkspaceFileViewerScreen(
          hostId: widget.hostId,
          workspaceId: widget.workspaceId,
          relativePath: preview.path,
          initialShortcut: WorkspaceFileShortcut.edit,
        ),
      ),
    );
    if (mounted) await _load(path: preview.path);
  }

  @override
  Widget build(BuildContext context) {
    final client = ref
        .watch(hostConnectionControllerProvider(widget.hostId))
        .value;
    final state = identical(client, _connection) ? _state : null;
    final snapshot = state?.snapshot;
    final target = widget.target;
    final preview = state?.preview;
    final previewText = preview == null
        ? null
        : switch (_previewTab) {
            'Base' => preview.base,
            'Current' => preview.ours,
            'Incoming' => preview.theirs,
            _ => preview.working,
          };
    final needsMainline =
        target != null &&
        (target.action == MobileGitIntegrationAction.cherryPick ||
            target.action == MobileGitIntegrationAction.revert) &&
        target.parents.length > 1;
    final canStart =
        target != null &&
        _canStart(target, snapshot) &&
        (!needsMainline || _mainline != null);
    return PopScope(
      canPop: !_mutating,
      child: Scaffold(
        appBar: AppBar(
          title: MobileText(
            target == null ? 'Git integration' : _label(target.action),
          ),
          actions: [
            IconButton(
              tooltip: mobileText(context, 'Refresh Git integration'),
              onPressed: _busy ? null : () => _load(),
              icon: const Icon(Icons.refresh),
            ),
          ],
        ),
        body: SafeArea(
          child: ListView(
            padding: const EdgeInsets.all(12),
            children: [
              if (_busy) const LinearProgressIndicator(),
              if (_notice != null)
                Padding(
                  padding: const EdgeInsets.symmetric(vertical: 12),
                  child: MobileText(_notice!),
                ),
              if (snapshot != null) ...[
                Text(
                  mobileText(context, 'Current branch: {branch}', {
                    'branch': snapshot.branch,
                  }),
                  style: Theme.of(context).textTheme.titleMedium,
                ),
                SelectableText('HEAD: ${snapshot.headOid}'),
                const SizedBox(height: 12),
                if (snapshot.merging) ...[
                  Text(
                    mobileText(context, 'Merge in progress'),
                    style: Theme.of(context).textTheme.titleLarge,
                  ),
                  for (final id in snapshot.mergeHeads)
                    SelectableText(
                      mobileText(context, 'Incoming: {id}', {'id': id}),
                    ),
                  const SizedBox(height: 8),
                  Text(
                    mobileText(context, '{count} unresolved conflicts', {
                      'count':
                          '${snapshot.conflicts.length}${snapshot.truncated ? "+" : ""}',
                    }),
                  ),
                  if (snapshot.truncated)
                    const MobileText(
                      'Conflict list is incomplete. Resolve remaining files on the Host.',
                    ),
                  if (preview != null) ...[
                    ListTile(
                      contentPadding: EdgeInsets.zero,
                      leading: IconButton(
                        icon: const Icon(Icons.arrow_back),
                        tooltip: mobileText(context, 'Back to conflicts'),
                        onPressed: _busy ? null : () => _load(),
                      ),
                      title: Text(preview.path),
                    ),
                    Wrap(
                      spacing: 6,
                      children: [
                        for (final tab in [
                          'Working',
                          'Current',
                          'Incoming',
                          'Base',
                        ])
                          ChoiceChip(
                            label: MobileText(tab),
                            selected: _previewTab == tab,
                            onSelected: _busy
                                ? null
                                : (_) => setState(() => _previewTab = tab),
                          ),
                      ],
                    ),
                    Container(
                      padding: const EdgeInsets.all(12),
                      constraints: const BoxConstraints(minHeight: 100),
                      color: Theme.of(context)
                          .colorScheme
                          .surfaceContainerHighest,
                      child: SelectableText(
                        previewText ?? '(File absent in this version)',
                        style: const TextStyle(fontFamily: 'monospace'),
                      ),
                    ),
                    const SizedBox(height: 8),
                    Wrap(
                      spacing: 8,
                      runSpacing: 8,
                      children: [
                        OutlinedButton(
                          onPressed: _busy
                              ? null
                              : () => _resolve(preview, 'ours'),
                          child: const MobileText('Use current'),
                        ),
                        OutlinedButton(
                          onPressed: _busy
                              ? null
                              : () => _resolve(preview, 'theirs'),
                          child: const MobileText('Use incoming'),
                        ),
                        if (preview.working != null)
                          OutlinedButton(
                            onPressed: _busy ? null : () => _edit(preview),
                            child: const MobileText('Edit working file'),
                          ),
                        FilledButton(
                          onPressed: _busy
                              ? null
                              : () => _resolve(preview, 'manual'),
                          child: const MobileText('Stage edited file'),
                        ),
                      ],
                    ),
                  ] else
                    for (final path in snapshot.conflicts)
                      ListTile(
                        contentPadding: EdgeInsets.zero,
                        leading: const Icon(Icons.warning_amber_outlined),
                        title: Text(path),
                        trailing: const Icon(Icons.chevron_right),
                        onTap: _busy || snapshot.truncated
                            ? null
                            : () => _load(path: path),
                      ),
                  const SizedBox(height: 16),
                  if (snapshot.canFinish) ...[
                    TextField(
                      controller: _message,
                      maxLines: 3,
                      onChanged: (_) => setState(() {}),
                      decoration: InputDecoration(
                        labelText: mobileText(context, 'Merge commit message'),
                        border: const OutlineInputBorder(),
                      ),
                    ),
                    const SizedBox(height: 8),
                    FilledButton.icon(
                      onPressed: _busy || _message.text.trim().isEmpty
                          ? null
                          : () => _confirm(
                              MobileGitIntegrationAction.finishMerge,
                              {'message': _message.text},
                              title: (context) =>
                                  mobileText(context, 'Finish merge?'),
                              description: (context) => mobileText(
                                context,
                                'Create a merge commit from the reviewed staged index and both parents.',
                              ),
                              label: mobileText(context, 'Finish merge'),
                            ),
                      icon: const Icon(Icons.check),
                      label: const MobileText('Finish merge'),
                    ),
                  ] else if (snapshot.conflicts.isEmpty)
                    const MobileText(
                      'Stage remaining changes and refresh before finishing the merge.',
                    ),
                  OutlinedButton.icon(
                    onPressed: _busy
                        ? null
                        : () => _confirm(
                            MobileGitIntegrationAction.abortMerge,
                            {},
                            title: (context) =>
                                mobileText(context, 'Abort merge?'),
                            description: (context) => mobileText(
                              context,
                              'Git will attempt to restore the pre-merge state. Merge resolutions may be lost.',
                            ),
                            label: mobileText(context, 'Abort merge'),
                          ),
                    icon: const Icon(Icons.close),
                    label: const MobileText('Abort merge'),
                  ),
                ] else if (target != null && !_started) ...[
                  Text(
                    mobileText(context, 'Target: {name}', {
                      'name': target.label,
                    }),
                    style: Theme.of(context).textTheme.titleMedium,
                  ),
                  SelectableText(target.oid),
                  const SizedBox(height: 8),
                  if (target.action == MobileGitIntegrationAction.reset) ...[
                    const MobileText('Reset mode'),
                    for (final mode in MobileGitResetMode.values)
                      ListTile(
                        contentPadding: EdgeInsets.zero,
                        leading: Icon(
                          _resetMode == mode
                              ? Icons.radio_button_checked
                              : Icons.radio_button_unchecked,
                        ),
                        title: Text(switch (mode) {
                          MobileGitResetMode.soft => mobileText(
                            context,
                            'Soft — keep staged',
                          ),
                          MobileGitResetMode.mixed => mobileText(
                            context,
                            'Mixed — keep working files',
                          ),
                          MobileGitResetMode.hard => mobileText(
                            context,
                            'Hard — replace tracked files',
                          ),
                        }),
                        subtitle: MobileText(_resetDescription(mode)),
                        selected: _resetMode == mode,
                        onTap: _busy
                            ? null
                            : () => setState(() => _resetMode = mode),
                      ),
                    if (snapshot.state != 'clean' ||
                        (_resetMode == MobileGitResetMode.hard &&
                            !snapshot.clean))
                      const MobileText(
                        'Finish other operations and commit or stash changes before hard reset.',
                      ),
                  ] else if (!snapshot.clean)
                    const MobileText(
                      'Commit or stash all changes and finish other Git operations before continuing.',
                    )
                  else if (target.action == MobileGitIntegrationAction.rebase ||
                      target.action ==
                          MobileGitIntegrationAction.rebaseCommit ||
                      target.action == MobileGitIntegrationAction.dropCommit)
                    const MobileText(
                      'This operation may rewrite local commit history. It does not push changes to a remote.',
                    )
                  else
                    const MobileText(
                      'The operation applies to the current worktree only. No remote push is performed.',
                    ),
                  if (needsMainline) ...[
                    const SizedBox(height: 8),
                    const MobileText(
                      'Select the mainline parent of this merge commit',
                    ),
                    for (var i = 0; i < target.parents.length; i++)
                      Padding(
                        padding: const EdgeInsets.only(bottom: 4),
                        child: ChoiceChip(
                          label: Text(
                            mobileText(context, 'Parent {index}: {id}', {
                              'index': i + 1,
                              'id': target.parents[i],
                            }),
                          ),
                          selected: _mainline == i + 1,
                          onSelected: _busy
                              ? null
                              : (_) => setState(() => _mainline = i + 1),
                        ),
                      ),
                  ],
                  const SizedBox(height: 12),
                  FilledButton(
                    onPressed: canStart ? () => _start(target) : null,
                    child: MobileText(_label(target.action)),
                  ),
                ] else if (snapshot.state == 'other')
                  const MobileText(
                    'Another Git operation is in progress. Finish or abort it in Terminal or on desktop.',
                  )
                else
                  const MobileText(
                    'No merge is in progress. Select a branch in Manage branches or a commit in History to start.',
                  ),
              ] else if (!_loading && _notice == null)
                const MobileText(
                  'Connection changed. Refresh Git integration.',
                ),
            ],
          ),
        ),
      ),
    );
  }
}
