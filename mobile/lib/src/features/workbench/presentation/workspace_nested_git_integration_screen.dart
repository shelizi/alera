import 'dart:async';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_nested_git_conflict_editor.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_nested_git_recovery_screen.dart';
import 'package:flutter/material.dart';

class WorkspaceNestedGitIntegrationScreen extends StatefulWidget {
  const WorkspaceNestedGitIntegrationScreen({
    super.key,
    required this.scope,
    required this.client,
    required this.isCurrent,
    this.allowWrites = true,
  });
  final MobileNestedGitScope scope;
  final MobileRuntimeClient client;
  final bool Function() isCurrent;
  final bool allowWrites;

  @override
  State<WorkspaceNestedGitIntegrationScreen> createState() =>
      _WorkspaceNestedGitIntegrationScreenState();
}

class _WorkspaceNestedGitIntegrationScreenState
    extends State<WorkspaceNestedGitIntegrationScreen> {
  Timer? _guard;
  MobileNestedIntegrationCatalog? _catalog;
  MobileNestedIntegrationReview? _review;
  MobileNestedIntegrationTarget? _target;
  MobileNestedIntegrationAction _action = MobileNestedIntegrationAction.merge;
  int? _mainline;
  Map<String, MobileNestedConflictChoice> _choices = {};
  Map<String, String> _manualContents = {};
  String _query = '';
  String? _error, _notice;
  bool _busy = false, _applying = false, _retired = false, _confirming = false;
  bool get _current => mounted && !_retired && widget.isCurrent();
  bool get _writable =>
      _current &&
      !_busy &&
      widget.allowWrites &&
      _catalog != null &&
      _action.canUse(_catalog!);
  bool get _needsMainline =>
      _action.requiresMainline && (_target?.parentCount ?? 0) > 1;

  @override
  void initState() {
    super.initState();
    _guard = Timer.periodic(const Duration(milliseconds: 400), (_) {
      if (!mounted || _retired || widget.isCurrent()) return;
      setState(() {
        _retired = true;
        _catalog = null;
        _review = null;
        _target = null;
        _choices.clear();
        _manualContents.clear();
        _busy = false;
        _applying = false;
        _confirming = false;
      });
      _guard?.cancel();
    });
    unawaited(_load(refreshScope: false));
  }

  @override
  void dispose() {
    _guard?.cancel();
    super.dispose();
  }

  Future<void> _load({
    bool refreshScope = true,
    String? expectedHead,
    String? notice,
  }) async {
    if (!_current || _busy) return;
    setState(() {
      _busy = true;
      _error = null;
      _notice = notice;
      _catalog = null;
      _review = null;
      _target = null;
      _mainline = null;
      _choices.clear();
      _manualContents.clear();
    });
    try {
      final scope = refreshScope
          ? await widget.client.loadNestedGitScope(
              widget.scope.workspaceId,
              widget.scope.gitRoot,
            )
          : widget.scope;
      if (!_current) return;
      if (scope.gitRoot != widget.scope.gitRoot ||
          scope.workspaceId != widget.scope.workspaceId ||
          scope.localBranches?.headOid == null ||
          scope.branch == null ||
          scope.detachedHead ||
          (expectedHead != null &&
              scope.localBranches?.headOid != expectedHead)) {
        throw const FormatException('Unexpected nested integration scope.');
      }
      final anchor = await widget.client.loadNestedGitHistory(scope);
      if (!_current) return;
      if (!identical(anchor.scope, scope) || anchor.offset != 0) {
        throw const FormatException('Unexpected integration anchor.');
      }
      final catalog = await widget.client.loadNestedGitIntegration(anchor);
      if (!_current) return;
      if (!identical(catalog.anchor, anchor)) {
        throw const FormatException('Unexpected integration catalog.');
      }
      setState(() => _catalog = catalog);
    } on Object {
      if (_current) {
        setState(() {
          _notice = null;
          _error = expectedHead == null
              ? 'Cannot verify nested integration. Refresh or return to Source Control.'
              : 'Operation receipt received, but the current HEAD could not be confirmed. Refresh before continuing.';
        });
      }
    } finally {
      if (_current) setState(() => _busy = false);
    }
  }

  String _label(MobileNestedIntegrationAction action) => switch (action) {
    MobileNestedIntegrationAction.merge => 'Merge',
    MobileNestedIntegrationAction.cherryPick => 'Cherry-pick',
    MobileNestedIntegrationAction.revert => 'Revert',
    MobileNestedIntegrationAction.resetSoft => 'Reset (Soft)',
    MobileNestedIntegrationAction.resetMixed => 'Reset (Mixed)',
    MobileNestedIntegrationAction.resetHard => 'Reset (Hard)',
    MobileNestedIntegrationAction.rebase => 'Rebase',
    MobileNestedIntegrationAction.dropCommit => 'Drop commit',
  };

  String _resultLabel(String result) => switch (result) {
    'fastForward' => 'Fast-forward merge',
    'mergeCommit' => 'Create a two-parent merge commit',
    'cherryPick' => 'Create a cherry-pick commit',
    'revert' => 'Create a revert commit',
    'upToDate' => 'Already up to date',
    'noChanges' => 'No changes to apply',
    'resetSoft' => 'Move HEAD only',
    'resetMixed' => 'Move HEAD and replace index',
    'resetHard' => 'Move HEAD, index and working files',
    'rebase' => 'Replay commits onto selected target',
    'dropCommit' => 'Drop selected commit and replay descendants',
    'rewriteBlocked' => 'History rewrite blocked',
    _ => 'Conflicts require review',
  };

  Future<void> _reviewSelection(
    MobileNestedIntegrationSelection selection,
  ) async {
    if (!_writable || !identical(selection.catalog, _catalog)) return;
    setState(() {
      _busy = true;
      _error = null;
      _notice = null;
    });
    try {
      final review = await widget.client.reviewNestedGitIntegration(selection);
      if (!_current || !identical(selection.catalog, _catalog)) return;
      if (!identical(review.selection, selection)) {
        throw const FormatException('Unexpected integration review.');
      }
      setState(() {
        _review = review;
        _choices = Map.of(selection.choices);
        _manualContents = Map.of(selection.manualContents);
      });
    } on Object {
      if (_current) {
        setState(() {
          _catalog = null;
          _review = null;
          _error = 'Integration review unavailable or changed. Refresh and review again.';
        });
      }
    } finally {
      if (_current) setState(() => _busy = false);
    }
  }

  bool _sameChoices(MobileNestedIntegrationReview review) =>
      _choices.length == review.selection.choices.length &&
      _manualContents.length == review.selection.manualContents.length &&
      _manualContents.entries.every(
        (entry) => review.selection.manualContents[entry.key] == entry.value,
      ) &&
      _choices.entries.every(
        (entry) => review.selection.choices[entry.key] == entry.value,
      );

  Future<void> _confirm(MobileNestedIntegrationReview review) async {
    if (!_writable ||
        !identical(review, _review) ||
        !review.canApply ||
        !_sameChoices(review)) {
      return;
    }
    setState(() => _confirming = true);
    var attempted = false;
    String? head;
    try {
      final selection = review.selection;
      final confirmed = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          scrollable: true,
          title: Text(
            mobileText(context, 'Confirm {action}?', {
              'action': mobileText(context, _label(selection.action)),
            }),
          ),
          content: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            children: [
              Text('/${selection.catalog.anchor.scope.gitRoot}'),
              Text(
                mobileText(context, 'Branch: {name}', {
                  'name': selection.catalog.anchor.scope.branch,
                }),
              ),
              const MobileText('Current HEAD'),
              SelectableText(
                selection.catalog.anchor.scope.localBranches!.headOid!,
              ),
              if (selection.target.branch != null)
                Text(
                  mobileText(
                    context,
                    selection.target.isRemote
                        ? 'Remote tracking: {branch}'
                        : 'Local source: {branch}',
                    {'branch': selection.target.branch},
                  ),
                ),
              if (selection.target.isRemote)
                const MobileText(
                  'Uses the last fetched remote-tracking commit. No automatic fetch, push or upstream changes.',
                ),
              const MobileText('Target commit'),
              SelectableText(selection.target.oid),
              if (selection.mainline != null)
                Text(
                  mobileText(context, 'Mainline parent: {index}', {
                    'index': selection.mainline,
                  }),
                ),
              const SizedBox(height: 8),
              MobileText(_resultLabel(review.result)),
              if (review.rewrite != null) ...[
                const MobileText('Reviewed new HEAD'),
                SelectableText(review.rewrite!.newHeadOid!),
                Text(
                  review.rewrite!.preservesIndex
                      ? mobileText(context, 'Index will be preserved.')
                      : mobileText(
                          context,
                          'Index will be replaced by the reviewed result.',
                        ),
                ),
                Text(
                  review.rewrite!.preservesWorkingFiles
                      ? mobileText(
                          context,
                          'Existing working files will be preserved.',
                        )
                      : mobileText(
                          context,
                          'Working files will change to the reviewed tree.',
                        ),
                ),
                const MobileText(
                  'This rewrites local history. Previous HEAD is recorded in ORIG_HEAD. Existing commit signatures are not retained when replayed. No remote refs will be changed.',
                ),
              ],
              Text(
                mobileText(
                  context,
                  '{files} changed files, {conflicts} reviewed conflicts.',
                  {
                    'files': review.changes.length,
                    'conflicts': review.conflicts.length,
                  },
                ),
              ),
              const MobileText(
                'Apply only the reviewed result to this repository. No remote operations.',
              ),
            ],
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              key: const ValueKey('nested-integrate-confirm'),
              style: selection.action.isRewrite
                  ? FilledButton.styleFrom(
                      backgroundColor: Theme.of(context).colorScheme.error,
                      foregroundColor: Theme.of(context).colorScheme.onError,
                    )
                  : null,
              onPressed: () => Navigator.pop(context, true),
              child: const MobileText('Apply'),
            ),
          ],
        ),
      );
      if (!_current ||
          !identical(review, _review) ||
          confirmed != true ||
          !_sameChoices(review)) {
        return;
      }
      attempted = true;
      setState(() {
        _busy = true;
        _applying = true;
        _confirming = false;
      });
      head = await widget.client.applyNestedGitIntegration(review);
      if (!_current) return;
    } on Object {
      if (_current) {
        setState(() {
          _catalog = null;
          _review = null;
          _error = attempted
              ? 'Integration result unconfirmed. Refresh before retrying. Inspect staged and working files if checkout was interrupted.'
              : 'Cannot confirm integration. Refresh and review again.';
        });
      }
    } finally {
      if (_current) {
        setState(() {
          _busy = false;
          _applying = false;
          _confirming = false;
        });
      }
    }
    if (head != null && _current) {
      await _load(expectedHead: head, notice: 'Integration completed.');
    }
  }

  Future<void> _previewConflict(
    MobileNestedIntegrationConflict conflict,
  ) async {
    if (!_current || _busy || !conflict.resolvable) return;
    var tab = 1;
    await showDialog<void>(
      context: context,
      builder: (context) => StatefulBuilder(
        builder: (context, setDialogState) {
          final content = [conflict.base, conflict.ours, conflict.theirs][tab];
          return AlertDialog(
            title: Text(
              conflict.path,
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
            ),
            content: SizedBox(
              width: 440,
              height: 300,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Wrap(
                    spacing: 4,
                    children: [
                      for (final item in [
                        (0, 'Base'),
                        (1, 'Ours'),
                        (2, 'Theirs'),
                      ])
                        ChoiceChip(
                          label: MobileText(item.$2),
                          selected: tab == item.$1,
                          onSelected: (_) =>
                              setDialogState(() => tab = item.$1),
                        ),
                    ],
                  ),
                  const Divider(),
                  Expanded(
                    child: SingleChildScrollView(
                      child: SelectableText(
                        content ??
                            mobileText(context, '(File absent on this side)'),
                        style: const TextStyle(fontFamily: 'monospace'),
                      ),
                    ),
                  ),
                ],
              ),
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(context),
                child: const MobileText('Close'),
              ),
            ],
          );
        },
      ),
    );
  }

  Future<void> _editConflict(
    MobileNestedIntegrationReview review,
    MobileNestedIntegrationConflict conflict,
  ) async {
    if (!_writable ||
        !identical(review, _review) ||
        !widget.client.supportsNestedGitRecovery ||
        !conflict.manualEditable) {
      return;
    }
    final text = await showNestedGitConflictEditor(
      context,
      path: conflict.path,
      initial: _manualContents[conflict.path] ?? conflict.ours!,
      base: conflict.base,
      ours: conflict.ours,
      theirs: conflict.theirs,
    );
    if (!_writable || !identical(review, _review) || text == null) {
      return;
    }
    setState(() {
      _choices[conflict.path] = MobileNestedConflictChoice.manual;
      _manualContents[conflict.path] = text;
    });
  }

  Future<void> _openRecovery(MobileNestedIntegrationCatalog catalog) async {
    if (!_current ||
        _busy ||
        !identical(catalog, _catalog) ||
        !widget.client.supportsNestedGitRecovery) {
      return;
    }
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => WorkspaceNestedGitRecoveryScreen(
          anchor: catalog.anchor,
          client: widget.client,
          allowWrites: widget.allowWrites,
          isCurrent: () => _current && identical(catalog, _catalog),
        ),
      ),
    );
    if (_current) {
      await _load();
    }
  }

  Widget _selectionView(MobileNestedIntegrationCatalog catalog) {
    final query = _query.trim().toLowerCase();
    final targets = catalog.targets
        .where(
          (target) =>
              _action.supportsTarget(target) &&
              (!target.isRemote ||
                  widget.client.supportsNestedGitRemoteIntegration) &&
              (target.summary.toLowerCase().contains(query) ||
                  target.oid.contains(query) ||
                  (target.branch?.toLowerCase().contains(query) ?? false)),
        )
        .toList();
    final selection = _target == null
        ? null
        : MobileNestedIntegrationSelection.select(
            catalog,
            _action,
            _target!,
            mainline: _mainline,
          );
    return ListView(
      padding: const EdgeInsets.all(12),
      children: [
        Text(
          '/${catalog.anchor.scope.gitRoot}',
          maxLines: 2,
          overflow: TextOverflow.ellipsis,
        ),
        Text(
          mobileText(context, 'Current branch: {branch}', {
            'branch': catalog.anchor.scope.branch,
          }),
        ),
        if (!catalog.clean && widget.client.supportsNestedGitRecovery)
          OutlinedButton.icon(
            key: const ValueKey('nested-integrate-recovery'),
            onPressed: _current && !_busy ? () => _openRecovery(catalog) : null,
            icon: const Icon(Icons.healing_outlined),
            label: const MobileText('Inspect / recover existing operation'),
          ),
        if (!catalog.clean)
          Text(
            widget.client.supportsNestedGitRewrite && catalog.canReset
                ? mobileText(
                    context,
                    'Soft and Mixed reset preserve working files. Commit or stash changes before other integration operations.',
                  )
                : mobileText(
                    context,
                    'Commit or stash changes and finish any existing Git operation before integration.',
                  ),
          ),
        if (catalog.truncated || catalog.omitted > 0)
          const MobileText(
            'Branch catalog is incomplete. Use desktop to integrate.',
          ),
        if (!widget.allowWrites)
          const MobileText(
            'Refresh Source Control before changing this repository.',
          ),
        const SizedBox(height: 8),
        DropdownButton<MobileNestedIntegrationAction>(
          key: const ValueKey('nested-integrate-action'),
          isExpanded: true,
          value: _action,
          items: MobileNestedIntegrationAction.values
              .where(
                (action) =>
                    !action.isRewrite || widget.client.supportsNestedGitRewrite,
              )
              .map(
                (action) => DropdownMenuItem(
                  value: action,
                  enabled: action.canUse(catalog),
                  child: MobileText(_label(action)),
                ),
              )
              .toList(),
          onChanged:
              _current &&
                  !_busy &&
                  widget.allowWrites &&
                  (catalog.canIntegrate ||
                      (catalog.canReset &&
                          widget.client.supportsNestedGitRewrite))
              ? (value) {
                  if (value != null) {
                    setState(() {
                      _action = value;
                      _mainline = null;
                      if (_target != null && !value.supportsTarget(_target!)) {
                        _target = null;
                      }
                    });
                  }
                }
              : null,
        ),
        if (_target != null)
          Text(
            mobileText(context, 'Selected: {target}', {
              'target': _target!.branch ?? _target!.oid.substring(0, 12),
            }),
          ),
        if (_action.isRewrite)
          Text(switch (_action) {
            MobileNestedIntegrationAction.resetSoft => mobileText(
              context,
              'Move HEAD; preserve the current index and working files.',
            ),
            MobileNestedIntegrationAction.resetMixed => mobileText(
              context,
              'Move HEAD and reset staged entries; preserve working files.',
            ),
            MobileNestedIntegrationAction.resetHard => mobileText(
              context,
              'Replace HEAD, index and working files. Requires a clean repository.',
            ),
            MobileNestedIntegrationAction.rebase => mobileText(
              context,
              'Replay up to 50 linear commits. Conflicts or empty replays are blocked without changing the checkout.',
            ),
            _ => mobileText(
              context,
              'Remove a non-root, non-merge commit and replay its linear descendants. Local history only.',
            ),
          }),
        if (_needsMainline) ...[
          const MobileText(
            'Select the parent used to replay this merge commit.',
          ),
          if (_target!.parentCount > 64)
            const MobileText('Too many parents for mobile. Use desktop.')
          else
            DropdownButton<int>(
              key: const ValueKey('nested-integrate-mainline'),
              isExpanded: true,
              value: _mainline,
              hint: const MobileText('Mainline parent'),
              items: List.generate(
                _target!.parentCount,
                (i) => DropdownMenuItem(
                  value: i + 1,
                  child: Text(
                    mobileText(context, 'Parent {index}', {'index': i + 1}),
                  ),
                ),
              ),
              onChanged: _writable
                  ? (value) => setState(() => _mainline = value)
                  : null,
            ),
        ],
        FilledButton.icon(
          key: const ValueKey('nested-integrate-review'),
          icon: const Icon(Icons.fact_check_outlined),
          label: Text(
            mobileText(context, 'Review {action}', {
              'action': mobileText(context, _label(_action)),
            }),
          ),
          onPressed: _writable && selection != null
              ? () => _reviewSelection(selection)
              : null,
        ),
        TextField(
          key: const ValueKey('nested-integrate-search'),
          enabled: !_busy,
          decoration: InputDecoration(
            prefixIcon: const Icon(Icons.search),
            hintText: mobileText(context, 'Find branch or recent commit'),
          ),
          onChanged: (value) => setState(() => _query = value),
        ),
        const SizedBox(height: 8),
        Text(
          widget.client.supportsNestedGitRemoteIntegration &&
                  (_action == MobileNestedIntegrationAction.merge ||
                      _action == MobileNestedIntegrationAction.rebase)
              ? mobileText(
                  context,
                  'Local branches, remote-tracking tips and recent commits',
                )
              : mobileText(context, 'Local branch tips and recent commits'),
        ),
        if (widget.client.supportsNestedGitRemoteIntegration &&
            !catalog.remoteComplete)
          const MobileText(
            'Remote-tracking catalog is incomplete. Fetch or inspect remotes on desktop.',
          ),
        for (final target in targets)
          ListTile(
            key: ValueKey(
              'nested-integrate-target-${target.isRemote ? 'remote-' : ''}${target.branch ?? target.oid}',
            ),
            dense: true,
            leading: Icon(
              target.isRemote
                  ? Icons.cloud_outlined
                  : target.branch == null
                  ? Icons.commit
                  : Icons.account_tree_outlined,
            ),
            title: Text(
              target.branch ?? target.summary,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
            subtitle: Text(
              '${target.oid.substring(0, 12)} · ${target.isRemote ? '${mobileText(context, 'Remote tracking')} · ' : ''}${target.branch == null ? mobileText(context, 'Commit') : target.summary}',
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
            ),
            selected: identical(_target, target),
            trailing: identical(_target, target)
                ? const Icon(Icons.check_circle_outline)
                : null,
            onTap: _writable
                ? () => setState(() {
                    _target = target;
                    _mainline = null;
                  })
                : null,
          ),
        if (targets.isEmpty)
          const Padding(
            padding: EdgeInsets.all(16),
            child: MobileText('No matching targets'),
          ),
      ],
    );
  }

  Widget _reviewView(MobileNestedIntegrationReview review) {
    final allChosen =
        review.conflicts.isNotEmpty &&
        review.conflicts.every(
          (c) => c.resolvable && _choices.containsKey(c.path),
        );
    final same = _sameChoices(review);
    return ListView(
      padding: const EdgeInsets.all(12),
      children: [
        Text(
          mobileText(context, _resultLabel(review.result)),
          style: Theme.of(context).textTheme.titleLarge,
        ),
        Text('/${review.selection.catalog.anchor.scope.gitRoot}'),
        Text(
          mobileText(context, 'Target: {name}', {
            'name':
                review.selection.target.branch ??
                review.selection.target.oid.substring(0, 12),
          }),
        ),
        const SizedBox(height: 8),
        if (review.result == 'conflict' || !same)
          const MobileText(
            'Choose a side or edit each supported conflict, then review the result. The index and working files have not been changed.',
          ),
        if (review.result == 'upToDate' || review.result == 'noChanges')
          const MobileText('Nothing needs to be applied.'),
        if (review.rewrite case final rewrite?) ...[
          const SizedBox(height: 8),
          Text(
            mobileText(context, 'Previous HEAD: {id}', {
              'id': rewrite.previousHeadOid,
            }),
            style: Theme.of(context).textTheme.bodySmall,
          ),
          if (rewrite.newHeadOid != null)
            Text(
              mobileText(context, 'New HEAD: {id}', {'id': rewrite.newHeadOid}),
              style: Theme.of(context).textTheme.bodySmall,
            ),
          if (rewrite.droppedOid != null)
            Text(
              mobileText(context, 'Drop: {id}', {'id': rewrite.droppedOid}),
              style: Theme.of(context).textTheme.bodySmall,
            ),
          if (rewrite.blockedCommitOid != null) ...[
            Text(
              rewrite.blockedReason == 'emptyCommit'
                  ? mobileText(
                      context,
                      'An empty or already-applied replay requires desktop review.',
                    )
                  : mobileText(
                      context,
                      'A replay conflict requires desktop resolution.',
                    ),
            ),
            Text(
              mobileText(context, 'Blocked commit: {id}', {
                'id': rewrite.blockedCommitOid,
              }),
            ),
            for (final path in rewrite.blockedPaths) Text(path),
            const MobileText('HEAD, index and working files have not changed.'),
          ],
          if (rewrite.replayed.isNotEmpty) ...[
            Text(
              mobileText(context, '{count} replayed commits', {
                'count': rewrite.replayed.length,
              }),
            ),
            for (final replay in rewrite.replayed)
              ListTile(
                dense: true,
                title: Text(
                  replay.summary,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                ),
                subtitle: Text(
                  '${replay.oldOid.substring(0, 12)} → ${replay.newOid.substring(0, 12)}',
                ),
              ),
          ],
          if (review.canApply) ...[
            Text(
              rewrite.preservesIndex
                  ? mobileText(context, 'Index preserved')
                  : mobileText(context, 'Index replaced'),
            ),
            Text(
              rewrite.preservesWorkingFiles
                  ? mobileText(context, 'Working files preserved')
                  : mobileText(context, 'Working files updated'),
            ),
            if (review.selection.action ==
                    MobileNestedIntegrationAction.resetMixed &&
                rewrite.indexChanges.isNotEmpty) ...[
              Text(
                mobileText(context, '{count} index changes', {
                  'count': rewrite.indexChanges.length,
                }),
              ),
              for (final change in rewrite.indexChanges)
                ListTile(
                  dense: true,
                  title: Text(change.path),
                  subtitle: Text(change.status),
                ),
            ],
          ],
        ],
        if (review.conflicts.isNotEmpty) ...[
          for (final conflict in review.conflicts)
            Card(
              child: Padding(
                padding: const EdgeInsets.all(8),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      conflict.path,
                      style: Theme.of(context).textTheme.titleSmall,
                    ),
                    if (!conflict.resolvable)
                      const MobileText(
                        'Binary, large or complex conflict. Resolve on desktop.',
                      )
                    else ...[
                      TextButton.icon(
                        key: ValueKey(
                          'nested-integrate-preview-${conflict.path}',
                        ),
                        onPressed: _busy
                            ? null
                            : () => _previewConflict(conflict),
                        icon: const Icon(Icons.preview_outlined),
                        label: const MobileText('Base / Ours / Theirs'),
                      ),
                      Wrap(
                        spacing: 8,
                        children: [
                          for (final choice in const [
                            MobileNestedConflictChoice.ours,
                            MobileNestedConflictChoice.theirs,
                          ])
                            ChoiceChip(
                              key: ValueKey(
                                'nested-integrate-${choice.name}-${conflict.path}',
                              ),
                              label: Text(
                                choice == MobileNestedConflictChoice.ours
                                    ? mobileText(context, 'Keep ours')
                                    : mobileText(context, 'Take theirs'),
                              ),
                              selected: _choices[conflict.path] == choice,
                              onSelected: _writable
                                  ? (selected) => setState(() {
                                      if (selected) {
                                        _choices[conflict.path] = choice;
                                      } else {
                                        _choices.remove(conflict.path);
                                      }
                                      _manualContents.remove(conflict.path);
                                    })
                                  : null,
                            ),
                        ],
                      ),
                      if (conflict.manualEditable &&
                          widget.client.supportsNestedGitRecovery)
                        OutlinedButton.icon(
                          key: ValueKey(
                            'nested-integrate-manual-${conflict.path}',
                          ),
                          onPressed: _writable
                              ? () => _editConflict(review, conflict)
                              : null,
                          icon: const Icon(Icons.edit_outlined),
                          label: Text(
                            _choices[conflict.path] ==
                                    MobileNestedConflictChoice.manual
                                ? mobileText(
                                    context,
                                    'Edit custom result (selected)',
                                  )
                                : mobileText(context, 'Edit custom result'),
                          ),
                        ),
                      if ((review.selection.action ==
                          MobileNestedIntegrationAction.revert))
                        const MobileText(
                          'Theirs is the inverse-change side of the revert.',
                        ),
                    ],
                  ],
                ),
              ),
            ),
          FilledButton.tonal(
            key: const ValueKey('nested-integrate-review-resolutions'),
            onPressed: _writable && allChosen && (!same || !review.canApply)
                ? () => _reviewSelection(
                    review.resolve(_choices, manualContents: _manualContents),
                  )
                : null,
            child: const MobileText('Review resolved result'),
          ),
        ],
        if (review.canApply && same) ...[
          Text(
            review.rewrite == null
                ? mobileText(context, '{count} changed files', {
                    'count': review.changes.length,
                  })
                : mobileText(context, '{count} HEAD tree changes', {
                    'count': review.changes.length,
                  }),
          ),
          Text(
            mobileText(context, 'Result tree: {id}', {'id': review.treeOid}),
          ),
          for (final change in review.changes)
            ListTile(
              dense: true,
              title: Text(change.path),
              subtitle: Text(change.status),
            ),
          FilledButton(
            key: const ValueKey('nested-integrate-apply'),
            onPressed: _writable && !_confirming
                ? () => _confirm(review)
                : null,
            child: Text(
              mobileText(context, 'Apply {action}', {
                'action': mobileText(context, _label(review.selection.action)),
              }),
            ),
          ),
        ],
        OutlinedButton(
          key: const ValueKey('nested-integrate-back-targets'),
          onPressed: !_busy && !_confirming
              ? () => setState(() {
                  _review = null;
                  _choices.clear();
                  _manualContents.clear();
                })
              : null,
          child: const MobileText('Back to targets'),
        ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final catalog = _catalog;
    final review = _review;
    return PopScope(
      canPop: !_applying,
      child: Scaffold(
        appBar: AppBar(
          title: const MobileText('Git integration'),
          actions: [
            IconButton(
              key: const ValueKey('nested-integrate-refresh'),
              tooltip: mobileText(context, 'Refresh Git integration'),
              onPressed: _current && !_busy && !_confirming ? _load : null,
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
              : Column(
                  children: [
                    if (_busy) const LinearProgressIndicator(),
                    if (_notice != null)
                      Padding(
                        padding: const EdgeInsets.all(8),
                        child: MobileText(_notice!),
                      ),
                    Expanded(
                      child: _error != null
                          ? Center(
                              child: Padding(
                                padding: const EdgeInsets.all(16),
                                child: MobileText(_error!),
                              ),
                            )
                          : catalog == null
                          ? const Center(child: CircularProgressIndicator())
                          : review == null
                          ? _selectionView(catalog)
                          : _reviewView(review),
                    ),
                  ],
                ),
        ),
      ),
    );
  }
}
