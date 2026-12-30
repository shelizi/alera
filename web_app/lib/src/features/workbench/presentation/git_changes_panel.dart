import 'dart:async';

import 'package:alera_management_ui/alera_management_ui.dart'
    show ManagementSpinner;
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/page_state.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/application/workspace_git_actions.dart';
import 'package:alera_web/src/features/workbench/application/workspace_history.dart';
import 'package:alera_web/src/features/workbench/application/workspace_merge.dart';
import 'package:alera_web/src/features/workbench/domain/changed_files.dart';
import 'package:alera_web/src/features/workbench/domain/source_control.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/change_list.dart';
import 'package:alera_web/src/features/workbench/presentation/change_menu.dart';
import 'package:alera_web/src/features/workbench/presentation/commit_box.dart';
import 'package:alera_web/src/features/workbench/presentation/commits_section.dart';
import 'package:alera_web/src/features/workbench/presentation/dense_field.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:alera_web/src/features/workbench/presentation/merge_banner.dart';
import 'package:alera_web/src/features/workbench/presentation/stashes_dialog.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Source Control of the selected workspace: the changes, what can be done with
/// them, and the commits below.
class const GitChangesPanel({
  super.key,
  required final String runtimeId,
  required final WorkspaceSummary workspace,
  required final ValueChanged<WorkbenchDocument> onOpen,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<GitChangesPanel> createState() => _GitChangesPanelState();
}

class _GitChangesPanelState extends ConsumerState<GitChangesPanel> {
  final _filter = TextEditingController();
  late final _store = ref.read(pageStateStoreProvider);
  late final _storeKey = 'changes/${widget.runtimeId}/${widget.workspace.id}';
  late Set<String> _collapsed = _store.strings(_storeKey);
  bool _busy = false;

  String get _workspaceId => widget.workspace.id;

  @override
  void dispose() {
    _filter.dispose();
    super.dispose();
  }

  Future<void> _run(Future<void> Function(WorkspaceGitActions git) act) async {
    final client = ref.read(hostConnectionProvider(widget.runtimeId)).value;
    if (_busy || client == null) return;
    setState(() => _busy = true);
    try {
      await act(.new(client: client, workspaceId: _workspaceId));
    } on Object catch (error) {
      if (mounted) showError(context, error);
    } finally {
      if (mounted) {
        setState(() => _busy = false);
        _refresh();
        ref.invalidate(workspaceHistoryProvider);
      }
    }
  }

  Future<void> _change(Future<String?> Function() change) => _run((_) async {
    final notice = await change();
    if (mounted && notice != null) showError(context, notice);
  });

  void _refresh() {
    refreshWorkspaceFiles(ref.invalidate);
    ref.invalidate(workspaceMergeStateProvider);
  }

  void _stage(List<String> paths, {required bool stage}) =>
      unawaited(_run((git) => git.stage(paths, stage: stage)));

  Future<void> _discard(List<String> paths) async {
    final confirmed = await confirmAction(
      context,
      title: 'Discard Changes?',
      message: paths.length == 1
          ? context.tr(
              'Unstaged changes to {path} will be lost. This cannot be undone.',
              {'path': paths.single},
            )
          : context.tr(
              'Unstaged changes to {count} files will be lost. This cannot be undone.',
              {'count': paths.length},
            ),
      action: 'Discard',
    );
    if (confirmed && mounted) await _run((git) => git.discardAll(paths));
  }

  Future<void> _ignore(String path) async {
    final confirmed = await confirmAction(
      context,
      title: 'Ignore This File?',
      message: context.tr('{path} is added to .gitignore.', {'path': path}),
      action: 'Ignore',
    );
    if (confirmed && mounted) await _run((git) => git.ignore(path));
  }

  Future<void> _merge({required bool finish}) async {
    if (!finish) {
      final confirmed = await confirmAction(
        context,
        title: 'Abort Merge?',
        message: 'The workspace returns to how it was before the merge.',
        action: 'Abort Merge',
      );
      if (!confirmed || !mounted) return;
    }
    await _run((git) {
      final merge = WorkspaceMerge(
        client: git.client,
        workspaceId: git.workspaceId,
      );
      return finish ? merge.finish() : merge.abort();
    });
  }

  Future<void> _commit(SourceControlState state, SourceControlAction action) =>
      _run((git) async {
        final provider = commitMessageProvider(widget.runtimeId, _workspaceId);
        await git.commit(
          ref.read(provider).trim(),
          shown: state.staged.toSet(),
        );
        if (mounted) ref.read(provider.notifier).write('');
        if (action == .commitPush) await git.push();
        if (action == .commitSync) await git.syncBoth();
      });

  void _act(SourceControlState state, SourceControlAction action) {
    final sync = state.sync;
    switch (action) {
      case .commit || .commitPush || .commitSync:
        unawaited(_commit(state, action));
      case .stageAll:
        _stage(state.stageable, stage: true);
      case .unstageAll:
        _stage(state.staged, stage: false);
      case .discardAll:
        unawaited(_discard(state.discardable));
      case .fetch:
        unawaited(_run((git) => git.sync(sync!, .fetch)));
      case .pull:
        unawaited(_run((git) => git.sync(sync!, .pull)));
      case .push || .publish:
        unawaited(_run((git) => git.sync(sync!, .push)));
      case .sync:
        unawaited(_run((git) => git.syncBoth()));
      case .stashes:
        final client = ref.read(hostConnectionProvider(widget.runtimeId)).value;
        if (client == null) return;
        unawaited(
          showDialog<void>(
            context: context,
            builder: (_) => StashesDialog(
              stashes: .new(client: client, workspaceId: _workspaceId),
              onChanged: () {
                if (mounted) _refresh();
              },
            ),
          ),
        );
    }
  }

  Future<void> _writeMessage(SourceControlState state) => _run((git) async {
    final message = await git.writeMessage(shown: state.staged.toSet());
    if (mounted) {
      ref
          .read(commitMessageProvider(widget.runtimeId, _workspaceId).notifier)
          .write(message);
    }
  });

  void _collapse(Set<String> keys) {
    setState(() => _collapsed = keys);
    _store.write(_storeKey, keys.isEmpty ? null : [...keys]);
  }

  void _toggle(String key) => _collapse(
    _collapsed.contains(key)
        ? _collapsed.difference({key})
        : {..._collapsed, key},
  );

  @override
  Widget build(BuildContext context) {
    final runtimeId = widget.runtimeId;
    final client = ref.watch(hostConnectionProvider(runtimeId)).value;
    final status = ref.watch(
      workspaceGitStatusProvider(runtimeId, _workspaceId),
    );
    final changes = changedFiles(status.value?.items ?? const []);
    final state = SourceControlState(
      changes: changes,
      sync: ref
          .watch(workspaceSyncStateProvider(runtimeId, _workspaceId))
          .value,
      canCommit: client?.supportsWorkspaceGitCommit ?? false,
      canDiscard: client?.supportsWorkspaceGitDiscard ?? false,
      canStash: client?.supportsWorkspaceGitStash ?? false,
    );
    return Material(
      color: AleraTokens.surface,
      child: LayoutBuilder(
        builder: (context, box) => Column(
          crossAxisAlignment: .stretch,
          children: [
            Expanded(
              // Everything above the list scrolls away when there is no room.
              child: LayoutBuilder(
                builder: (context, room) {
                  final head = _head(client, state);
                  final list = _list(status, state, client);
                  return room.maxHeight < _headHeight + _listMinHeight
                      ? ListView(
                          children: [
                            head,
                            SizedBox(height: _listMinHeight, child: list),
                          ],
                        )
                      : Column(
                          crossAxisAlignment: .stretch,
                          children: [
                            head,
                            Expanded(child: list),
                          ],
                        );
                },
              ),
            ),
            CommitsSection(
              runtimeId: runtimeId,
              workspaceId: _workspaceId,
              onOpen: widget.onOpen,
              run: _change,
              available: box.maxHeight,
            ),
          ],
        ),
      ),
    );
  }

  /// What the head takes at most without a merge in progress.
  static const _headHeight = 290.0;
  static const _listMinHeight = 160.0;

  Widget _head(MobileRuntimeClient? client, SourceControlState state) {
    final layout = ref.watch(
      workbenchLayoutControllerProvider.select(
        (layout) => (tree: layout.changesAsTree, areas: layout.changesByArea),
      ),
    );
    final arrange = ref.read(workbenchLayoutControllerProvider.notifier);
    final merge = ref
        .watch(workspaceMergeStateProvider(widget.runtimeId, _workspaceId))
        .value;
    final message = ref.watch(
      commitMessageProvider(widget.runtimeId, _workspaceId),
    );
    final count = state.changes.length;
    final sync = state.sync;
    final text = Theme.of(context).textTheme;
    final all = _all(state, layout.tree, layout.areas);
    final anyOpen = all.any((key) => !_collapsed.contains(key));
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(
            AleraTokens.space12,
            AleraTokens.space6,
            AleraTokens.space6,
            AleraTokens.space6,
          ),
          child: Row(
            children: [
              Expanded(
                child: Tr(
                  count == 1 ? '1 change' : '{count} changes',
                  values: {'count': count},
                  overflow: .ellipsis,
                  style: text.labelMedium,
                ),
              ),
              if (client?.supportsWorkspaceGitCommit ?? false)
                _action(
                  'Write a Message With AI',
                  LucideIcons.sparkles,
                  _busy || state.staged.isEmpty
                      ? null
                      : () => unawaited(_writeMessage(state)),
                ),
              _action(
                layout.areas ? 'Show All Changes' : 'Group by Staged State',
                layout.areas ? LucideIcons.layers : LucideIcons.layers2,
                () => arrange.listChanges(byArea: !layout.areas),
              ),
              _action(
                layout.tree ? 'Show Flat List' : 'Show Tree',
                layout.tree ? LucideIcons.list : LucideIcons.listTree,
                () => arrange.listChanges(asTree: !layout.tree),
              ),
              _action(
                anyOpen ? 'Collapse All' : 'Expand All',
                anyOpen
                    ? LucideIcons.chevronsDownUp
                    : LucideIcons.chevronsUpDown,
                all.isEmpty ? null : () => _collapse(anyOpen ? all : {}),
              ),
              _action('Refresh Changes', LucideIcons.refreshCw, _refresh),
            ],
          ),
        ),
        SizedBox(
          height: 1,
          child: _busy
              ? const LinearProgressIndicator()
              : const ColoredBox(color: AleraTokens.borderSubtle),
        ),
        if (merge != null && merge.merging)
          MergeBanner(
            state: merge,
            enabled: !_busy,
            onFinish: () => unawaited(_merge(finish: true)),
            onAbort: () => unawaited(_merge(finish: false)),
          ),
        Padding(
          padding: const EdgeInsets.all(AleraTokens.space8),
          child: Column(
            crossAxisAlignment: .stretch,
            spacing: AleraTokens.space8,
            children: [
              if (client?.supportsWorkspaceGitCommit ?? false)
                CommitMessageField(
                  key: ValueKey(_workspaceId),
                  runtimeId: widget.runtimeId,
                  workspaceId: _workspaceId,
                ),
              SourceControlButton(
                state: state,
                busy: _busy,
                hasMessage: message.trim().isNotEmpty,
                onAction: (action) => _act(state, action),
              ),
              if (sync != null)
                Text(
                  [
                    sync.branch ?? context.tr('Detached HEAD'),
                    sync.upstream?.label ?? context.tr('No upstream'),
                    if (state.ahead > 0)
                      context.tr('ahead {count}', {'count': state.ahead}),
                    if (state.behind > 0)
                      context.tr('behind {count}', {'count': state.behind}),
                  ].join(' · '),
                  maxLines: 1,
                  overflow: .ellipsis,
                  style: text.labelSmall?.copyWith(
                    color: AleraTokens.foregroundMuted,
                  ),
                ),
              DenseField(
                controller: _filter,
                hintText: 'Filter files',
                onChanged: (_) => setState(() {}),
              ),
            ],
          ),
        ),
      ],
    );
  }

  /// The keys of everything that can be collapsed.
  Set<String> _all(SourceControlState state, bool tree, bool areas) => {
    for (final line in changeLines(
      state.changes,
      byArea: areas,
      asTree: tree,
      collapsed: const {},
    ))
      if (line case ChangeGroupLine(:final key) || ChangeFolderLine(:final key))
        key,
  };

  Widget _list(
    AsyncValue<MobileWorkspaceGitStatus> status,
    SourceControlState state,
    MobileRuntimeClient? client,
  ) {
    final layout = ref.watch(workbenchLayoutControllerProvider);
    final lines = changeLines(
      state.changes,
      byArea: layout.changesByArea,
      asTree: layout.changesAsTree,
      collapsed: _collapsed,
      filter: _filter.text,
    );
    final canStage =
        !_busy &&
        status.hasValue &&
        (client?.supportsWorkspaceGitStage ?? false);
    final onStage = canStage ? _stage : null;
    final onDiscard = canStage && state.canDiscard
        ? (List<String> paths) => unawaited(_discard(paths))
        : null;
    if (status case AsyncValue(isLoading: false, error: final error?)) {
      return AleraEmptyState(message: context.tr(errorText(error)));
    }
    if (!status.hasValue) {
      return const Center(child: ManagementSpinner.indeterminate());
    }
    if (lines.isEmpty) {
      return AleraEmptyState(
        message: context.tr(
          state.changes.isEmpty ? 'No changes.' : 'No matching files.',
        ),
      );
    }
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        if (status.requireValue.truncated)
          Padding(
            padding: const EdgeInsets.all(AleraTokens.space8),
            child: Tr(
              'Only the first {count} files are listed. Update the Host to see more.',
              values: {'count': status.requireValue.items.length},
              style: Theme.of(context).textTheme.bodySmall
                  ?.copyWith(color: AleraTokens.warning),
            ),
          ),
        Expanded(
          child: ChangeList(
            lines: lines,
            changes: state.changes,
            collapsed: _collapsed,
            onToggle: _toggle,
            onOpen: (change) => widget.onOpen(
              .new(path: change.$1.relativePath, area: change.$2),
            ),
            onMenu: (change, position) => showChangeMenu(
              context,
              position,
              change: change,
              client: client,
              workspaceId: _workspaceId,
              onOpen: widget.onOpen,
              onStage: onStage,
              onDiscard: onDiscard,
              onIgnore: _busy ? null : (path) => unawaited(_ignore(path)),
            ),
            onStage: onStage,
            onDiscard: onDiscard,
          ),
        ),
      ],
    );
  }

  Widget _action(String tooltip, IconData icon, VoidCallback? onPressed) =>
      IconAction(
        tooltip: tooltip,
        icon: icon,
        size: AleraWebTokens.stripButtonSize,
        iconSize: AleraWebTokens.iconMd,
        onPressed: onPressed,
      );
}
