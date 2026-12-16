import 'dart:async';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_status_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_nested_git_commit_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_nested_git_history_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_nested_git_remote_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_nested_git_stash_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_nested_git_tag_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_nested_git_integration_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// An explicit, route-local nested repository inspection. None of the legacy
/// workspace-root mutation actions is mounted in this scoped view.
class WorkspaceNestedGitScopeScreen extends ConsumerStatefulWidget {
  const WorkspaceNestedGitScopeScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.workspaceName,
    required this.gitRoot,
    required this.client,
    required this.isCurrent,
    this.onVerified,
  });
  final String hostId;
  final String workspaceId;
  final String workspaceName;
  final String gitRoot;
  final MobileRuntimeClient client;
  final bool Function() isCurrent;
  final ValueChanged<MobileNestedGitScope>? onVerified;

  @override
  ConsumerState<WorkspaceNestedGitScopeScreen> createState() =>
      _WorkspaceNestedGitScopeScreenState();
}

class _WorkspaceNestedGitScopeScreenState
    extends ConsumerState<WorkspaceNestedGitScopeScreen> {
  MobileNestedGitScope? _scope;
  bool _loading = false;
  bool _mutating = false;
  bool _awaitingInteraction = false;
  bool _writeUnconfirmed = false;
  String? _writeNotice;
  bool get _busy => _loading || _mutating;
  bool _canWrite(MobileNestedGitScope scope) =>
      _current &&
      !_busy &&
      !_writeUnconfirmed &&
      !scope.readOnly &&
      widget.client.supportsNestedGitWrites &&
      scope.branch != null &&
      !scope.detachedHead;
  bool _stageSupported(MobileNestedGitScope scope) =>
      widget.client.supportsNestedGitWrites &&
      (!scope.readOnly ||
          widget.client.supportsNestedGitLinkedIndex &&
              scope.linkedIndexSupported);
  bool _commitSupported(MobileNestedGitScope scope) =>
      widget.client.supportsNestedGitWrites &&
      (!scope.readOnly ||
          widget.client.supportsNestedGitLinkedCommit &&
              scope.linkedCommitSupported);
  bool _canStage(MobileNestedGitScope scope) =>
      _current &&
      !_busy &&
      !_writeUnconfirmed &&
      _stageSupported(scope) &&
      scope.canStage;
  bool _canCommit(MobileNestedGitScope scope) =>
      _current &&
      !_busy &&
      !_writeUnconfirmed &&
      _commitSupported(scope) &&
      scope.canCommit;
  bool _canGitlink(MobileNestedGitScope scope, {bool unstage = false}) =>
      _current &&
      !_busy &&
      !_writeUnconfirmed &&
      widget.client.supportsNestedGitGitlink &&
      (!unstage || widget.client.supportsNestedGitGitlinkUnstage) &&
      MobileNestedGitlinkReview.canReview(scope, unstage: unstage);
  bool _canCheckoutSubmodule(MobileNestedGitScope scope) =>
      _current &&
      !_busy &&
      !_writeUnconfirmed &&
      widget.client.supportsNestedGitSubmoduleCheckout &&
      MobileNestedSubmoduleCheckoutReview.canReview(scope);
  bool _retired = false;
  String? _error;
  Timer? _guard;
  int _epoch = 0;
  bool get _current => mounted && !_retired && widget.isCurrent();

  @override
  void initState() {
    super.initState();
    _guard = Timer.periodic(
      const Duration(milliseconds: 400),
      (_) => _checkScope(),
    );
    unawaited(_refresh());
  }

  void _checkScope() {
    if (!mounted || _retired || widget.isCurrent()) return;
    setState(() {
      _retired = true;
      _epoch++;
      _scope = null;
      _loading = false;
      _mutating = false;
      _awaitingInteraction = false;
      _error = 'Host or folder changed. Reopen Source Control from Explorer.';
    });
    _guard?.cancel();
  }

  @override
  void dispose() {
    _guard?.cancel();
    super.dispose();
  }

  Future<void> _refresh() async {
    if (!_current || _busy) return;
    final epoch = ++_epoch;
    setState(() {
      _scope = null;
      _error = null;
      _writeUnconfirmed = false;
      _writeNotice = null;
      _loading = true;
    });
    try {
      final scope = await widget.client.loadNestedGitScope(
        widget.workspaceId,
        widget.gitRoot,
      );
      if (!_current || epoch != _epoch) return;
      if (scope.workspaceId != widget.workspaceId ||
          scope.gitRoot != widget.gitRoot) {
        throw const FormatException('Unexpected repository scope');
      }
      setState(() => _scope = scope);
      widget.onVerified?.call(scope);
    } on Object {
      if (_current && epoch == _epoch) {
        setState(
          () => _error = 'Cannot inspect this folder as an independent Git repository. It may be a normal folder, a linked worktree, another registered workspace, or unavailable.',
        );
      }
    } finally {
      if (mounted && epoch == _epoch) setState(() => _loading = false);
    }
  }

  Future<void> _openPatch(
    MobileNestedGitScope scope,
    MobileWorkspaceGitStatusEntry entry,
    MobileGitDiffArea area,
  ) async {
    if (!_current || _busy || !identical(scope, _scope)) return;
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => _NestedGitPatchScreen(
          scope: scope,
          entry: entry,
          area: area,
          client: widget.client,
          isCurrent: () => _current && identical(scope, _scope),
        ),
      ),
    );
  }

  List<String> _groupPaths(
    MobileNestedGitScope scope,
    MobileGitDiffArea area,
  ) => scope
      .changes(area)
      .where(
        (entry) =>
            canStageNestedGitChange(entry, area != MobileGitDiffArea.staged),
      )
      .map((entry) => entry.relativePath)
      .toList(growable: false);

  Future<void> _stage(
    MobileNestedGitScope scope,
    List<String> paths,
    bool stage,
  ) async {
    if (!_canStage(scope) ||
        !identical(scope, _scope) ||
        !validNestedGitStageSelection(scope, paths, stage)) {
      return;
    }
    final epoch = _epoch;
    setState(() {
      _mutating = true;
      _writeNotice = null;
    });
    var attempted = false;
    var success = false;
    try {
      final review = await widget.client.reviewNestedGitStage(
        scope,
        paths,
        stage,
      );
      if (!_current || epoch != _epoch || !identical(scope, _scope)) return;
      if (!identical(review.scope, scope) ||
          review.stage != stage ||
          review.paths.length != paths.length ||
          List.generate(
            paths.length,
            (i) => paths[i] == review.paths[i],
          ).any((same) => !same)) {
        throw const FormatException('Unexpected nested stage review');
      }
      if (!mounted) return;
      setState(() => _awaitingInteraction = true);
      final approved = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: Text(
            stage
                ? mobileText(context, 'Stage selected files?')
                : mobileText(context, 'Unstage selected files?'),
          ),
          content: SingleChildScrollView(
            child: Text(
              mobileText(
                context,
                '/{root}\nBranch: {branch}\n\n{paths}\n\nOnly this repository’s Git index changes. Working files are kept.',
                {
                  'root': scope.gitRoot,
                  'branch':
                      review.branch ?? mobileText(context, 'Detached HEAD'),
                  'paths': paths.join('\n'),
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
              child: Text(
                stage
                    ? mobileText(context, 'Stage')
                    : mobileText(context, 'Unstage'),
              ),
            ),
          ],
        ),
      );
      if (!_current ||
          epoch != _epoch ||
          approved != true ||
          !identical(scope, _scope)) {
        return;
      }
      attempted = true;
      setState(() => _awaitingInteraction = false);
      await widget.client.applyNestedGitStage(review);
      if (!_current || epoch != _epoch) return;
      success = true;
    } on Object {
      if (_current && epoch == _epoch) {
        setState(() {
          _writeUnconfirmed = true;
          _writeNotice = attempted
              ? 'Staging result unconfirmed. Refresh Git status before retrying.'
              : 'Cannot review selected changes. Refresh Git status.';
        });
      }
    } finally {
      if (mounted && epoch == _epoch) {
        setState(() {
          _mutating = false;
          _awaitingInteraction = false;
        });
      }
    }
    if (success && _current && epoch == _epoch) await _refresh();
  }

  Future<void> _stageGitlink(
    MobileNestedGitScope scope, {
    bool unstage = false,
  }) async {
    if (!_canGitlink(scope, unstage: unstage) || !identical(scope, _scope)) {
      return;
    }
    final epoch = _epoch;
    setState(() {
      _mutating = true;
      _writeNotice = null;
    });
    var attempted = false;
    var success = false;
    try {
      final review = unstage
          ? await widget.client.reviewNestedGitlinkUnstage(scope)
          : await widget.client.reviewNestedGitlink(scope);
      if (!_current || epoch != _epoch || !identical(scope, _scope)) return;
      if (!identical(review.scope, scope) || review.unstage != unstage) {
        throw const FormatException('Unexpected parent gitlink review.');
      }
      if (!mounted) return;
      setState(() => _awaitingInteraction = true);
      final approved = await showDialog<bool>(
        context: context,
        builder: (dialogContext) => AlertDialog(
          title: Text(
            unstage
                ? mobileText(dialogContext, 'Unstage parent gitlink?')
                : mobileText(dialogContext, 'Stage parent gitlink?'),
          ),
          scrollable: true,
          content: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                mobileText(dialogContext, 'Parent: /{root}', {
                  'root': review.parentRoot,
                }),
              ),
              Text(
                mobileText(dialogContext, 'Path: {path}', {
                  'path': review.relativePath,
                }),
              ),
              Text(
                mobileText(dialogContext, 'Parent branch: {branch}', {
                  'branch':
                      review.parentBranch ??
                      mobileText(dialogContext, 'Detached HEAD'),
                }),
              ),
              const SizedBox(height: 8),
              const MobileText('Recorded gitlink'),
              SelectableText(review.previousGitlinkOid),
              const SizedBox(height: 8),
              const MobileText('New gitlink'),
              SelectableText(review.newGitlinkOid),
              const SizedBox(height: 8),
              Text(
                unstage
                    ? mobileText(
                        dialogContext,
                        'Restore the parent HEAD gitlink in the parent index only. The submodule HEAD, index and working files remain unchanged.',
                      )
                    : mobileText(
                        dialogContext,
                        'Only the parent index records this commit. Neither repository is checked out, committed, or pushed. Uncommitted submodule files are not included.',
                      ),
              ),
            ],
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(dialogContext, false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              key: const ValueKey('nested-gitlink-confirm'),
              onPressed: () => Navigator.pop(dialogContext, true),
              child: Text(
                unstage
                    ? mobileText(dialogContext, 'Unstage gitlink')
                    : mobileText(dialogContext, 'Stage gitlink'),
              ),
            ),
          ],
        ),
      );
      if (!_current ||
          epoch != _epoch ||
          approved != true ||
          !identical(scope, _scope)) {
        return;
      }
      attempted = true;
      setState(() => _awaitingInteraction = false);
      await widget.client.applyNestedGitlink(review);
      if (!_current || epoch != _epoch) return;
      success = true;
    } on Object {
      if (_current && epoch == _epoch) {
        setState(() {
          _writeUnconfirmed = true;
          _writeNotice = attempted
              ? 'Parent gitlink result unconfirmed. Refresh before retrying.'
              : 'Cannot review parent gitlink. Refresh Git status.';
        });
      }
    } finally {
      if (mounted && epoch == _epoch) {
        setState(() {
          _mutating = false;
          _awaitingInteraction = false;
        });
      }
    }
    if (success && _current && epoch == _epoch) await _refresh();
  }

  Future<void> _checkoutSubmodule(MobileNestedGitScope scope) async {
    if (!_canCheckoutSubmodule(scope) || !identical(scope, _scope)) return;
    final epoch = _epoch;
    setState(() {
      _mutating = true;
      _writeNotice = null;
    });
    var attempted = false;
    var success = false;
    try {
      final review = await widget.client.reviewNestedSubmoduleCheckout(scope);
      if (!_current || epoch != _epoch || !identical(scope, _scope)) return;
      if (!identical(review.scope, scope)) {
        throw const FormatException('Unexpected submodule checkout review.');
      }
      if (!mounted) return;
      setState(() => _awaitingInteraction = true);
      final approved = await showDialog<bool>(
        context: context,
        builder: (dialogContext) => AlertDialog(
          title: const MobileText('Checkout recorded commit?'),
          scrollable: true,
          content: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                mobileText(dialogContext, 'Submodule: /{root}', {
                  'root': scope.gitRoot,
                }),
              ),
              const MobileText('Current HEAD'),
              SelectableText(review.previousHeadOid),
              const SizedBox(height: 8),
              const MobileText('Recorded gitlink (target)'),
              SelectableText(review.targetOid),
              const SizedBox(height: 8),
              const MobileText(
                'Checkout will detach HEAD and update only this submodule index and working files. Parent index, parent HEAD and existing branches are unchanged. No fetch or push.',
              ),
              if (review.retainedRef != null)
                Text(
                  mobileText(
                    dialogContext,
                    'Previous commit retained by {ref}',
                    {'ref': review.retainedRef},
                  ),
                ),
              Text(
                mobileText(dialogContext, '{count} changed paths', {
                  'count': review.changes.length,
                }),
              ),
              for (final change in review.changes)
                Text('${change['status']}: ${change['path']}'),
            ],
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(dialogContext, false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              key: const ValueKey('nested-submodule-checkout-confirm'),
              onPressed: () => Navigator.pop(dialogContext, true),
              child: const MobileText('Checkout'),
            ),
          ],
        ),
      );
      if (!_current ||
          epoch != _epoch ||
          approved != true ||
          !identical(scope, _scope)) {
        return;
      }
      attempted = true;
      setState(() => _awaitingInteraction = false);
      await widget.client.applyNestedSubmoduleCheckout(review);
      if (!_current || epoch != _epoch) return;
      success = true;
    } on Object {
      if (_current && epoch == _epoch) {
        setState(() {
          _writeUnconfirmed = true;
          _writeNotice = attempted
              ? 'Submodule checkout result unconfirmed. Refresh before retrying.'
              : 'Cannot review recorded submodule checkout. Refresh or inspect on desktop.';
        });
      }
    } finally {
      if (mounted && epoch == _epoch) {
        setState(() {
          _mutating = false;
          _awaitingInteraction = false;
        });
      }
    }
    if (success && _current && epoch == _epoch) await _refresh();
  }

  Future<void> _openCommit(MobileNestedGitScope scope) async {
    if (!_canCommit(scope) || !identical(scope, _scope)) return;
    setState(() {
      _mutating = true;
      _awaitingInteraction = true;
    });
    try {
      await Navigator.of(context).push<bool>(
        MaterialPageRoute(
          builder: (_) => WorkspaceNestedGitCommitScreen(
            scope: scope,
            client: widget.client,
            isCurrent: () => _current && identical(scope, _scope),
          ),
        ),
      );
    } finally {
      if (mounted) {
        setState(() {
          _mutating = false;
          _awaitingInteraction = false;
        });
      }
    }
    if (_current) await _refresh();
  }

  Future<void> _openWorkspaceRoot() async {
    if (!_current || _busy) return;
    // This is an explicit switch back to the original workspace root. Never
    // pass a nested-relative file or nested scope to the legacy write API.
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => WorkspaceGitStatusScreen(
          hostId: widget.hostId,
          workspaceId: widget.workspaceId,
          workspaceName: widget.workspaceName,
        ),
      ),
    );
    if (_current) await _refresh();
  }

  Future<void> _openHistory(MobileNestedGitScope scope) async {
    if (!_current ||
        _busy ||
        !identical(scope, _scope) ||
        scope.localBranches?.headOid == null ||
        !widget.client.supportsNestedGitHistory) {
      return;
    }
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => WorkspaceNestedGitHistoryScreen(
          scope: scope,
          client: widget.client,
          isCurrent: () => _current && identical(scope, _scope),
        ),
      ),
    );
    if (_current) await _refresh();
  }

  Future<void> _openRemotes(MobileNestedGitScope scope) async {
    if (!_current ||
        _busy ||
        !identical(scope, _scope) ||
        scope.readOnly ||
        scope.localBranches?.headOid == null ||
        !widget.client.supportsNestedGitRemote) {
      return;
    }
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => WorkspaceNestedGitRemoteScreen(
          scope: scope,
          client: widget.client,
          allowSync: !_writeUnconfirmed,
          isCurrent: () => _current && identical(scope, _scope),
        ),
      ),
    );
    if (_current) await _refresh();
  }

  bool _canStash(MobileNestedGitScope scope) =>
      _current &&
      !_busy &&
      !_writeUnconfirmed &&
      !scope.readOnly &&
      widget.client.supportsNestedGitStash &&
      scope.branch != null &&
      !scope.detachedHead &&
      scope.localBranches?.headOid != null;

  Future<void> _openStashes(MobileNestedGitScope scope) async {
    if (!_current ||
        _busy ||
        !identical(scope, _scope) ||
        !widget.client.supportsNestedGitStash ||
        scope.branch == null ||
        scope.localBranches?.headOid == null) {
      return;
    }
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => WorkspaceNestedGitStashScreen(
          scope: scope,
          client: widget.client,
          allowWrites: !_writeUnconfirmed,
          isCurrent: () => _current && identical(scope, _scope),
        ),
      ),
    );
    if (_current) await _refresh();
  }

  Future<void> _discard(
    MobileNestedGitScope scope,
    MobileWorkspaceGitStatusEntry entry, {
    bool ignore = false,
  }) async {
    if (!_canStash(scope) ||
        !identical(scope, _scope) ||
        (ignore
            ? !widget.client.supportsNestedGitStashBatchIgnore ||
                  !canIgnoreNestedGitChange(entry)
            : !canDiscardNestedGitChange(entry))) {
      return;
    }
    final epoch = _epoch;
    setState(() {
      _mutating = true;
      _writeNotice = null;
    });
    var attempted = false;
    var success = false;
    MobileGitIgnoreResult? ignoreResult;
    try {
      final catalog = await widget.client.loadNestedGitStashes(scope);
      if (!_current || epoch != _epoch || !identical(scope, _scope)) return;
      if (!identical(catalog.scope, scope)) {
        throw const FormatException('Unexpected nested stash scope.');
      }
      final selection = MobileNestedGitStashSelection.select(
        catalog,
        ignore
            ? MobileNestedGitStashAction.ignore
            : MobileNestedGitStashAction.discard,
        path: entry.relativePath,
      );
      if (selection == null) {
        throw const FormatException('Discard unavailable.');
      }
      final review = await widget.client.reviewNestedGitStash(selection);
      if (!_current || epoch != _epoch || !identical(scope, _scope)) return;
      if (!identical(review.selection, selection) ||
          review.paths.length != 1 ||
          review.paths.single != entry.relativePath) {
        throw const FormatException('Unexpected discard review.');
      }
      if (!mounted) return;
      setState(() => _awaitingInteraction = true);
      final confirmed = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: Text(
            ignore
                ? mobileText(context, 'Ignore untracked file?')
                : mobileText(context, 'Discard unstaged changes?'),
          ),
          scrollable: true,
          content: Text(
            ignore
                ? mobileText(
                    context,
                    '/{root}\n{path}\n\nAppend {pattern} to this repository’s .gitignore. The file and index will be preserved.',
                    {
                      'root': scope.gitRoot,
                      'path': entry.relativePath,
                      'pattern': review.ignorePattern,
                    },
                  )
                : mobileText(
                    context,
                    '/{root}\n{path}\n\nRestore this working file from the Git index. Staged changes and all other files stay unchanged. Unstaged edits will be lost.',
                    {'root': scope.gitRoot, 'path': entry.relativePath},
                  ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              key: ValueKey(
                ignore ? 'nested-ignore-confirm' : 'nested-discard-confirm',
              ),
              style: ignore
                  ? null
                  : FilledButton.styleFrom(
                      backgroundColor: Theme.of(context).colorScheme.error,
                      foregroundColor: Theme.of(context).colorScheme.onError,
                    ),
              onPressed: () => Navigator.pop(context, true),
              child: Text(
                ignore
                    ? mobileText(context, 'Ignore')
                    : mobileText(context, 'Discard'),
              ),
            ),
          ],
        ),
      );
      if (!_current ||
          epoch != _epoch ||
          !identical(scope, _scope) ||
          confirmed != true) {
        return;
      }
      attempted = true;
      setState(() => _awaitingInteraction = false);
      if (ignore) {
        ignoreResult = await widget.client.applyNestedGitIgnore(review);
      } else {
        await widget.client.applyNestedGitStash(review);
      }
      if (!_current || epoch != _epoch) return;
      success = true;
    } on Object {
      if (_current && epoch == _epoch) {
        setState(() {
          _writeUnconfirmed = true;
          _writeNotice = attempted
              ? (ignore
                    ? 'Ignore result unconfirmed. Refresh Git status before retrying.'
                    : 'Discard result unconfirmed. Refresh Git status before retrying.')
              : 'Cannot review this file. Refresh Git status.';
        });
      }
    } finally {
      if (mounted && epoch == _epoch) {
        setState(() {
          _mutating = false;
          _awaitingInteraction = false;
        });
      }
    }
    if (success && _current && epoch == _epoch) {
      await _refresh();
      if (mounted && _current && ignoreResult != null) {
        final result = ignoreResult;
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: Text(
              result.ignored
                  ? mobileText(context, 'File ignored. Contents preserved.')
                  : mobileText(
                      context,
                      'Rule saved, but another ignore rule overrides it. Review .gitignore.',
                    ),
            ),
          ),
        );
      }
    }
  }

  Future<void> _openIntegration(MobileNestedGitScope scope) async {
    if (!_current ||
        _busy ||
        !identical(scope, _scope) ||
        scope.readOnly ||
        !widget.client.supportsNestedGitIntegration ||
        scope.branch == null ||
        scope.detachedHead ||
        scope.localBranches?.headOid == null) {
      return;
    }
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => WorkspaceNestedGitIntegrationScreen(
          scope: scope,
          client: widget.client,
          allowWrites: !_writeUnconfirmed,
          isCurrent: () => _current && identical(scope, _scope),
        ),
      ),
    );
    if (_current) await _refresh();
  }

  Future<void> _openTags(MobileNestedGitScope scope) async {
    if (!_current ||
        _busy ||
        !identical(scope, _scope) ||
        scope.readOnly ||
        !widget.client.supportsNestedGitTags ||
        scope.localBranches?.headOid == null) {
      return;
    }
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => WorkspaceNestedGitTagScreen(
          scope: scope,
          client: widget.client,
          allowWrites: !_writeUnconfirmed,
          isCurrent: () => _current && identical(scope, _scope),
        ),
      ),
    );
    if (_current) await _refresh();
  }

  Future<void> _openBranches(MobileNestedGitScope scope) async {
    if (!_current ||
        _busy ||
        !identical(scope, _scope) ||
        scope.displayBranches == null) {
      return;
    }
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => _NestedGitBranchScreen(
          scope: scope,
          client: widget.client,
          allowWrites:
              _canWrite(scope) ||
              (_current &&
                  !_busy &&
                  !_writeUnconfirmed &&
                  scope.linkedBranchCreateSupported &&
                  widget.client.supportsNestedGitBranchWrites),
          isCurrent: () => _current && identical(scope, _scope),
        ),
      ),
    );
    if (_current) await _refresh();
  }

  @override
  Widget build(BuildContext context) {
    ref.listen(
      hostConnectionControllerProvider(widget.hostId),
      (_, _) => _checkScope(),
    );
    final scope = _current ? _scope : null;
    return Scaffold(
      appBar: AppBar(
        title: const MobileText('Source Control Root'),
        actions: [
          IconButton(
            tooltip: mobileText(context, 'Refresh nested repository'),
            onPressed: _current && !_busy ? _refresh : null,
            icon: const Icon(Icons.refresh),
          ),
        ],
      ),
      body: SafeArea(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 8, 16, 12),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    '/${widget.gitRoot}',
                    style: Theme.of(context).textTheme.titleMedium,
                    maxLines: 3,
                    overflow: TextOverflow.ellipsis,
                  ),
                  Text(switch (scope?.kind) {
                    MobileNestedGitKind.linkedWorktree =>
                      _stageSupported(scope!)
                          ? mobileText(
                              context,
                              'Linked worktree · Scoped changes',
                            )
                          : mobileText(context, 'Linked worktree · Read-only'),
                    MobileNestedGitKind.submodule =>
                      _stageSupported(scope!)
                          ? mobileText(
                              context,
                              'Git submodule · Scoped changes',
                            )
                          : mobileText(context, 'Git submodule · Read-only'),
                    _ =>
                      widget.client.supportsNestedGitWrites
                          ? mobileText(context, 'Nested repository')
                          : mobileText(
                              context,
                              'Nested repository · Read-only',
                            ),
                  }),
                  if (scope?.readOnly == true) ...[
                    if (_stageSupported(scope!))
                      Text(
                        _commitSupported(scope) && scope.canCommit
                            ? mobileText(
                                context,
                                'Stage and commit this checkout only. Shared branch management is unavailable.',
                              )
                            : mobileText(
                                context,
                                'Stage and unstage this checkout only. Commit requires an eligible attached branch.',
                              ),
                      ),
                    Text(
                      mobileText(context, 'Metadata owner: {path}', {
                        'path': scope.metadataOwner!.isEmpty
                            ? '/'
                            : '/${scope.metadataOwner}',
                      }),
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                    ),
                    if (scope.gitlinkOid != null)
                      Text(
                        mobileText(
                          context,
                          'Recorded gitlink: {id} · {status}',
                          {
                            'id': scope.gitlinkOid!.substring(0, 12),
                            'status':
                                scope.gitlinkOid == scope.localBranches?.headOid
                                ? mobileText(context, 'Matches checkout')
                                : mobileText(context, 'Checkout differs'),
                          },
                        ),
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                      ),
                    if (widget.client.supportsNestedGitGitlink &&
                        MobileNestedGitlinkReview.canReview(scope))
                      OutlinedButton.icon(
                        key: const ValueKey('nested-gitlink-stage'),
                        onPressed: _canGitlink(scope)
                            ? () => _stageGitlink(scope)
                            : null,
                        icon: const Icon(Icons.add_link),
                        label: const MobileText('Stage parent gitlink'),
                      ),
                    if (widget.client.supportsNestedGitGitlinkUnstage &&
                        MobileNestedGitlinkReview.canReview(
                          scope,
                          unstage: true,
                        ))
                      OutlinedButton.icon(
                        key: const ValueKey('nested-gitlink-unstage'),
                        onPressed: _canGitlink(scope, unstage: true)
                            ? () => _stageGitlink(scope, unstage: true)
                            : null,
                        icon: const Icon(Icons.link_off),
                        label: const MobileText('Unstage parent gitlink'),
                      ),
                    if (widget.client.supportsNestedGitSubmoduleCheckout &&
                        scope.kind == MobileNestedGitKind.submodule &&
                        scope.gitlinkOid != scope.localBranches?.headOid)
                      OutlinedButton.icon(
                        key: const ValueKey('nested-submodule-checkout'),
                        onPressed: _canCheckoutSubmodule(scope)
                            ? () => _checkoutSubmodule(scope)
                            : null,
                        icon: const Icon(Icons.check_circle_outline),
                        label: const MobileText('Checkout recorded commit'),
                      ),
                  ],
                  if (scope != null)
                    Text(
                      scope.detachedHead
                          ? mobileText(context, 'Detached HEAD')
                          : scope.branch ??
                                mobileText(context, 'No branch / unborn HEAD'),
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                    ),
                  if (scope?.truncated == true)
                    const MobileText('First 200 changes only.'),
                ],
              ),
            ),
            if (_busy && !_awaitingInteraction) const LinearProgressIndicator(),
            if (_writeNotice != null)
              Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: 16,
                  vertical: 8,
                ),
                child: MobileText(_writeNotice!),
              ),
            Expanded(
              child: _error != null
                  ? ListView(
                      padding: const EdgeInsets.all(16),
                      children: [
                        MobileText(_error!),
                        if (_current)
                          TextButton(
                            onPressed: _refresh,
                            child: const MobileText('Retry'),
                          ),
                      ],
                    )
                  : scope == null
                  ? const SizedBox.shrink()
                  : scope.items.isEmpty
                  ? const Center(
                      child: MobileText(
                        'No eligible changes in this repository.',
                      ),
                    )
                  : ListView(
                      children: [
                        for (final area in [
                          MobileGitDiffArea.staged,
                          MobileGitDiffArea.unstaged,
                          MobileGitDiffArea.untracked,
                        ])
                          if (scope.changes(area).isNotEmpty) ...[
                            Padding(
                              padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
                              child: Row(
                                children: [
                                  Expanded(
                                    child: Text(
                                      '${mobileText(context, area.label)} · ${scope.changes(area).length}',
                                      style: Theme.of(context)
                                          .textTheme
                                          .titleSmall,
                                    ),
                                  ),
                                  if (_canStage(scope) &&
                                      !scope.truncated &&
                                      _groupPaths(scope, area).length > 1 &&
                                      _groupPaths(scope, area).length <=
                                          maxNestedGitStagePaths)
                                    TextButton(
                                      onPressed: () => _stage(
                                        scope,
                                        _groupPaths(scope, area),
                                        area != MobileGitDiffArea.staged,
                                      ),
                                      child: Text(
                                        area == MobileGitDiffArea.staged
                                            ? mobileText(context, 'Unstage all')
                                            : mobileText(context, 'Stage all'),
                                      ),
                                    ),
                                ],
                              ),
                            ),
                            for (final entry in scope.changes(area))
                              ListTile(
                                key: ValueKey(
                                  'nested-git-${area.name}-${entry.relativePath}',
                                ),
                                leading: const Icon(Icons.difference_outlined),
                                title: Text(
                                  entry.relativePath,
                                  maxLines: 2,
                                  overflow: TextOverflow.ellipsis,
                                ),
                                subtitle: Text(entry.status),
                                trailing: Row(
                                  mainAxisSize: MainAxisSize.min,
                                  children: [
                                    if (!scope.readOnly &&
                                        area == MobileGitDiffArea.untracked &&
                                        widget
                                            .client
                                            .supportsNestedGitStashBatchIgnore &&
                                        canIgnoreNestedGitChange(entry))
                                      IconButton(
                                        key: ValueKey(
                                          'nested-ignore-${entry.relativePath}',
                                        ),
                                        tooltip: mobileText(
                                          context,
                                          'Ignore untracked file',
                                        ),
                                        onPressed: _canStash(scope)
                                            ? () => _discard(
                                                scope,
                                                entry,
                                                ignore: true,
                                              )
                                            : null,
                                        icon: const Icon(
                                          Icons.visibility_off_outlined,
                                        ),
                                      ),
                                    if (!scope.readOnly &&
                                        area == MobileGitDiffArea.unstaged &&
                                        widget.client.supportsNestedGitStash &&
                                        canDiscardNestedGitChange(entry))
                                      IconButton(
                                        key: ValueKey(
                                          'nested-discard-${entry.relativePath}',
                                        ),
                                        tooltip: mobileText(
                                          context,
                                          'Discard unstaged changes',
                                        ),
                                        onPressed: _canStash(scope)
                                            ? () => _discard(scope, entry)
                                            : null,
                                        icon: const Icon(Icons.restore),
                                      ),
                                    if (_stageSupported(scope) &&
                                        canStageNestedGitChange(
                                          entry,
                                          area != MobileGitDiffArea.staged,
                                        ))
                                      IconButton(
                                        key: ValueKey(
                                          'nested-stage-${area.name}-${entry.relativePath}',
                                        ),
                                        tooltip:
                                            area == MobileGitDiffArea.staged
                                            ? mobileText(
                                                context,
                                                'Unstage {path}',
                                                {'path': entry.relativePath},
                                              )
                                            : mobileText(
                                                context,
                                                'Stage {path}',
                                                {'path': entry.relativePath},
                                              ),
                                        onPressed: _canStage(scope)
                                            ? () => _stage(
                                                scope,
                                                [entry.relativePath],
                                                area !=
                                                    MobileGitDiffArea.staged,
                                              )
                                            : null,
                                        icon: Icon(
                                          area == MobileGitDiffArea.staged
                                              ? Icons.remove_circle_outline
                                              : Icons.add_circle_outline,
                                        ),
                                      )
                                    else
                                      const Icon(Icons.chevron_right),
                                  ],
                                ),
                                onTap: _busy
                                    ? null
                                    : () => _openPatch(scope, entry, area),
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
                  if (scope?.localBranches?.headOid != null &&
                      widget.client.supportsNestedGitHistory)
                    Row(
                      children: [
                        Expanded(
                          child: OutlinedButton.icon(
                            key: const ValueKey('nested-git-history'),
                            onPressed: _current && !_busy
                                ? () => _openHistory(scope!)
                                : null,
                            icon: const Icon(Icons.history),
                            label: const MobileText('Git history'),
                          ),
                        ),
                        if (scope?.readOnly == false &&
                            widget.client.supportsNestedGitTags) ...[
                          const SizedBox(width: 8),
                          Expanded(
                            child: OutlinedButton.icon(
                              key: const ValueKey('nested-git-tags'),
                              onPressed: _current && !_busy
                                  ? () => _openTags(scope!)
                                  : null,
                              icon: const Icon(Icons.sell_outlined),
                              label: const MobileText('Tags'),
                            ),
                          ),
                        ],
                      ],
                    ),
                  if (scope?.displayBranches != null)
                    OutlinedButton.icon(
                      key: const ValueKey('nested-git-branches'),
                      onPressed: _current && !_busy
                          ? () => _openBranches(scope!)
                          : null,
                      icon: const Icon(Icons.account_tree_outlined),
                      label: const MobileText('Local branches'),
                    ),
                  if (scope?.localBranches?.headOid != null &&
                      scope?.readOnly == false &&
                      scope?.branch != null &&
                      widget.client.supportsNestedGitIntegration)
                    OutlinedButton.icon(
                      key: const ValueKey('nested-git-integration'),
                      onPressed: _current && !_busy
                          ? () => _openIntegration(scope!)
                          : null,
                      icon: const Icon(Icons.merge_type),
                      label: const MobileText('Git integration'),
                    ),
                  if (scope?.localBranches?.headOid != null &&
                      scope?.readOnly == false &&
                      widget.client.supportsNestedGitRemote)
                    OutlinedButton.icon(
                      key: const ValueKey('nested-git-remotes'),
                      onPressed: _current && !_busy
                          ? () => _openRemotes(scope!)
                          : null,
                      icon: const Icon(Icons.cloud_outlined),
                      label: const MobileText('Remote branches'),
                    ),
                  if (scope?.localBranches?.headOid != null &&
                      scope?.readOnly == false &&
                      scope?.branch != null &&
                      widget.client.supportsNestedGitStash)
                    OutlinedButton.icon(
                      key: const ValueKey('nested-git-stashes'),
                      onPressed: _current && !_busy
                          ? () => _openStashes(scope!)
                          : null,
                      icon: const Icon(Icons.inventory_2_outlined),
                      label: const MobileText('Stashes'),
                    ),
                  if (scope != null &&
                      _commitSupported(scope) &&
                      scope.canCommit &&
                      scope.items.any((item) => item.staged))
                    FilledButton.icon(
                      key: const ValueKey('nested-git-commit'),
                      onPressed: _canCommit(scope)
                          ? () => _openCommit(scope)
                          : null,
                      icon: const Icon(Icons.check),
                      label: const MobileText('Review staged commit'),
                    ),
                  OutlinedButton.icon(
                    key: const ValueKey('nested-git-workspace-root'),
                    onPressed: _current && !_busy ? _openWorkspaceRoot : null,
                    icon: const Icon(Icons.account_tree_outlined),
                    label: const MobileText('Open workspace-root Git'),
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

class _NestedGitBranchScreen extends StatefulWidget {
  const _NestedGitBranchScreen({
    required this.scope,
    required this.client,
    required this.allowWrites,
    required this.isCurrent,
  });
  final MobileNestedGitScope scope;
  final MobileRuntimeClient client;
  final bool allowWrites;
  final bool Function() isCurrent;

  @override
  State<_NestedGitBranchScreen> createState() => _NestedGitBranchScreenState();
}

class _NestedGitBranchScreenState extends State<_NestedGitBranchScreen> {
  Timer? _guard;
  bool _retired = false;
  bool _busy = false;
  bool _interacting = false;
  bool _unconfirmed = false;
  String? _notice;
  String _query = '';
  late MobileNestedGitScope _scope;
  bool get _current => mounted && !_retired && widget.isCurrent();
  bool get _writeSupported =>
      (!_scope.readOnly || _scope.linkedBranchCreateSupported) &&
      widget.allowWrites &&
      widget.client.supportsNestedGitBranchWrites;
  bool get _canWrite =>
      _current &&
      !_busy &&
      !_unconfirmed &&
      _writeSupported &&
      _scope.displayBranches?.truncated == false &&
      (_scope.readOnly || (_scope.branch != null && !_scope.detachedHead));

  @override
  void initState() {
    super.initState();
    _scope = widget.scope;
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

  String _label(MobileNestedGitBranchAction action) => switch (action) {
    MobileNestedGitBranchAction.create => 'Create branch',
    MobileNestedGitBranchAction.checkout => 'Switch branch',
    MobileNestedGitBranchAction.rename => 'Rename branch',
    MobileNestedGitBranchAction.delete => 'Delete merged branch',
  };

  Future<void> _loadScope() async {
    final scope = await widget.client.loadNestedGitScope(
      widget.scope.workspaceId,
      widget.scope.gitRoot,
    );
    if (!_current) return;
    if (scope.workspaceId != widget.scope.workspaceId ||
        scope.gitRoot != widget.scope.gitRoot ||
        scope.kind != widget.scope.kind ||
        scope.metadataOwner != widget.scope.metadataOwner ||
        scope.displayBranches == null) {
      throw const FormatException('Nested branch catalog changed');
    }
    setState(() {
      _scope = scope;
      _unconfirmed = false;
    });
  }

  Future<void> _refresh() async {
    if (!_current || _busy) return;
    setState(() {
      _busy = true;
      _notice = null;
    });
    try {
      await _loadScope();
    } on Object {
      if (_current) {
        setState(() {
          _unconfirmed = true;
          _notice = 'Cannot refresh branches. Return to Source Control.';
        });
      }
    } finally {
      if (_current) setState(() => _busy = false);
    }
  }

  Future<String?> _newName(MobileNestedGitBranchAction action) async {
    var name = '';
    return showDialog<String>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        title: MobileText(_label(action)),
        content: TextField(
          key: const ValueKey('nested-branch-name'),
          autofocus: true,
          autocorrect: false,
          enableSuggestions: false,
          decoration: InputDecoration(
            labelText: mobileText(dialogContext, 'New local branch name'),
          ),
          onChanged: (value) => name = value,
          onSubmitted: (value) => Navigator.pop(dialogContext, value),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(dialogContext),
            child: const MobileText('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(dialogContext, name),
            child: const MobileText('Review'),
          ),
        ],
      ),
    );
  }

  Future<void> _operate(
    MobileNestedGitBranch source,
    MobileNestedGitBranchAction action,
  ) async {
    if (!_canWrite) return;
    final scope = _scope;
    setState(() {
      _busy = true;
      _interacting = true;
      _notice = null;
    });
    var attempted = false;
    try {
      String? destination;
      if (action == MobileNestedGitBranchAction.create ||
          action == MobileNestedGitBranchAction.rename) {
        destination = await _newName(action);
        if (!_current || destination == null) return;
      }
      if (!_current || !identical(scope, _scope)) return;
      if (!validNestedBranchAction(scope, source, action, destination)) {
        setState(() => _notice = 'Invalid or unavailable branch selection.');
        return;
      }
      setState(() => _interacting = false);
      final review = await widget.client.reviewNestedGitBranch(
        scope,
        source,
        action,
        destination,
      );
      if (!_current || !identical(scope, _scope)) return;
      if (!identical(review.scope, scope) ||
          review.action != action ||
          review.source.name != source.name ||
          review.source.oid != source.oid ||
          review.destination != destination) {
        throw const FormatException('Unexpected nested branch review');
      }
      setState(() => _interacting = true);
      if (!mounted) return;
      final operationDescription = !scope.readOnly
          ? 'Only this independent repository will change.'
          : switch (action) {
              MobileNestedGitBranchAction.create => 'Create a shared local branch in the verified repository. HEAD, indexes and working files remain unchanged.',
              MobileNestedGitBranchAction.checkout => 'Switch only this linked worktree. Other worktree HEADs, indexes and shared branch targets remain unchanged.',
              MobileNestedGitBranchAction.rename => 'Rename this unoccupied shared local branch, preserving its commit and reflog. HEADs, indexes and working files remain unchanged.',
              MobileNestedGitBranchAction.delete => 'Delete this unoccupied local branch only if fully merged into the current HEAD. No remote branch is deleted.',
            };
      final approved = await showDialog<bool>(
        context: context,
        builder: (dialogContext) => AlertDialog(
          title: Text(
            mobileText(dialogContext, '{action}?', {
              'action': mobileText(dialogContext, _label(action)),
            }),
          ),
          content: SingleChildScrollView(
            child: Text(
              [
                '/${scope.gitRoot}',
                mobileText(dialogContext, 'Current: {branch}', {
                  'branch':
                      scope.branch ??
                      mobileText(dialogContext, 'Detached HEAD'),
                }),
                mobileText(dialogContext, 'Selected: {target}', {
                  'target': source.name,
                }),
                mobileText(dialogContext, 'Commit: {id}', {'id': source.oid}),
                if (destination != null)
                  mobileText(dialogContext, 'New: {name}', {
                    'name': destination,
                  }),
                '',
                mobileText(dialogContext, operationDescription),
                if (review.targetTreeOid != null) ...[
                  mobileText(dialogContext, 'Changed files ({count}):', {
                    'count': review.changes.length,
                  }),
                  for (final row in review.changes)
                    "${row['status']}: ${row['path']}",
                  '',
                ],

                mobileText(
                  dialogContext,
                  'No remote operations or forced checkout.',
                ),
              ].join('\n'),
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(dialogContext, false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              key: const ValueKey('nested-branch-confirm'),
              onPressed: () => Navigator.pop(dialogContext, true),
              child: const MobileText('Confirm'),
            ),
          ],
        ),
      );
      if (!_current || !identical(scope, _scope) || approved != true) return;
      attempted = true;
      setState(() => _interacting = false);
      await widget.client.applyNestedGitBranch(review);
      if (!_current) return;
      await _loadScope();
      if (_current) setState(() => _notice = 'Branch operation completed.');
    } on Object {
      if (_current) {
        setState(() {
          _unconfirmed = attempted;
          _notice = attempted
              ? 'Branch result unconfirmed. Refresh before retrying.'
              : 'Branch review refused. Check for dirty files, branches occupied by another worktree, protected or unmerged branches, or refresh.';
        });
      }
    } finally {
      if (_current) {
        setState(() {
          _busy = false;
          _interacting = false;
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final catalog = _scope.displayBranches!;
    final items =
        catalog.items
            .where(
              (item) => item.name.toLowerCase().contains(_query.toLowerCase()),
            )
            .toList()
          ..sort((a, b) {
            if (a.current != b.current) return a.current ? -1 : 1;
            return a.name.compareTo(b.name);
          });
    return Scaffold(
      appBar: AppBar(
        title: const MobileText('Local branches'),
        actions: [
          IconButton(
            tooltip: mobileText(context, 'Refresh local branches'),
            onPressed: _current && !_busy ? _refresh : null,
            icon: const Icon(Icons.refresh),
          ),
        ],
      ),
      body: SafeArea(
        child: _retired || !widget.isCurrent()
            ? const Center(
                child: MobileText(
                  'Repository scope changed. Return to Source Control.',
                ),
              )
            : Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Padding(
                    padding: const EdgeInsets.all(12),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          '/${widget.scope.gitRoot}',
                          maxLines: 2,
                          overflow: TextOverflow.ellipsis,
                        ),
                        Text(
                          _writeSupported
                              ? (_scope.readOnly
                                    ? (_scope.linkedBranchCheckoutSupported
                                          ? mobileText(
                                              context,
                                              'Local branches · Linked worktree',
                                            )
                                          : mobileText(
                                              context,
                                              'Local branches · Create only',
                                            ))
                                    : mobileText(
                                        context,
                                        'Local branches · Independent repository',
                                      ))
                              : mobileText(
                                  context,
                                  'Local branches · Read-only',
                                ),
                        ),
                        if (catalog.truncated)
                          const MobileText('First 512 branches only.'),
                        if (_writeSupported &&
                            (!_scope.readOnly ||
                                _scope.linkedBranchCheckoutSupported) &&
                            (_scope.items.isNotEmpty || _scope.truncated))
                          const MobileText(
                            'Commit pending changes before switching branches.',
                          ),
                        TextField(
                          key: const ValueKey('nested-branch-search'),
                          decoration: InputDecoration(
                            labelText: mobileText(
                              context,
                              'Search local branches',
                            ),
                            prefixIcon: const Icon(Icons.search),
                          ),
                          onChanged: (value) => setState(() => _query = value),
                        ),
                      ],
                    ),
                  ),
                  if (_busy && !_interacting) const LinearProgressIndicator(),
                  if (_notice != null)
                    Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 12),
                      child: MobileText(_notice!),
                    ),
                  Expanded(
                    child: items.isEmpty
                        ? const Center(
                            child: MobileText('No matching local branches.'),
                          )
                        : ListView.builder(
                            itemCount: items.length,
                            itemBuilder: (_, index) {
                              final branch = items[index];
                              final occupied =
                                  _scope.linkedBranchCheckoutOccupied?.any(
                                    (name) =>
                                        name.toLowerCase() ==
                                        branch.name.toLowerCase(),
                                  ) ??
                                  false;
                              return ListTile(
                                key: ValueKey('nested-branch-${branch.name}'),
                                leading: Icon(
                                  branch.current
                                      ? Icons.check_circle
                                      : Icons.account_tree_outlined,
                                ),
                                selected: branch.current,
                                title: Text(
                                  branch.name,
                                  maxLines: 2,
                                  overflow: TextOverflow.ellipsis,
                                ),
                                subtitle: Text(
                                  branch.current
                                      ? mobileText(context, 'Current · {id}', {
                                          'id': branch.oid.substring(0, 12),
                                        })
                                      : occupied
                                      ? mobileText(
                                          context,
                                          'Other worktree · {id}',
                                          {'id': branch.oid.substring(0, 12)},
                                        )
                                      : branch.oid.substring(0, 12),
                                ),
                                trailing: !_writeSupported
                                    ? null
                                    : PopupMenuButton<
                                        MobileNestedGitBranchAction
                                      >(
                                        key: ValueKey(
                                          'nested-branch-actions-${branch.name}',
                                        ),
                                        tooltip: mobileText(
                                          context,
                                          'Actions for {name}',
                                          {'name': branch.name},
                                        ),
                                        enabled: _canWrite,
                                        onSelected: (action) =>
                                            _operate(branch, action),
                                        itemBuilder: (_) => [
                                          PopupMenuItem(
                                            value: MobileNestedGitBranchAction
                                                .create,
                                            child: MobileText(
                                              _label(
                                                MobileNestedGitBranchAction
                                                    .create,
                                              ),
                                            ),
                                          ),
                                          if (!_scope.readOnly ||
                                              _scope
                                                  .linkedBranchCheckoutSupported)
                                            PopupMenuItem(
                                              value: MobileNestedGitBranchAction
                                                  .checkout,
                                              enabled: validNestedBranchAction(
                                                _scope,
                                                branch,
                                                MobileNestedGitBranchAction
                                                    .checkout,
                                                null,
                                              ),
                                              child: MobileText(
                                                _label(
                                                  MobileNestedGitBranchAction
                                                      .checkout,
                                                ),
                                              ),
                                            ),
                                          if (!_scope.readOnly ||
                                              _scope.linkedBranchEditSupported)
                                            PopupMenuItem(
                                              value: MobileNestedGitBranchAction
                                                  .rename,
                                              enabled: canEditNestedBranch(
                                                _scope,
                                                branch,
                                              ),
                                              child: MobileText(
                                                _label(
                                                  MobileNestedGitBranchAction
                                                      .rename,
                                                ),
                                              ),
                                            ),
                                          if (!_scope.readOnly ||
                                              _scope.linkedBranchEditSupported)
                                            PopupMenuItem(
                                              value: MobileNestedGitBranchAction
                                                  .delete,
                                              enabled: validNestedBranchAction(
                                                _scope,
                                                branch,
                                                MobileNestedGitBranchAction
                                                    .delete,
                                                null,
                                              ),
                                              child: MobileText(
                                                _label(
                                                  MobileNestedGitBranchAction
                                                      .delete,
                                                ),
                                              ),
                                            ),
                                        ],
                                      ),
                              );
                            },
                          ),
                  ),
                ],
              ),
      ),
    );
  }
}

class _NestedGitPatchScreen extends StatefulWidget {
  const _NestedGitPatchScreen({
    required this.scope,
    required this.entry,
    required this.area,
    required this.client,
    required this.isCurrent,
  });
  final MobileNestedGitScope scope;
  final MobileWorkspaceGitStatusEntry entry;
  final MobileGitDiffArea area;
  final MobileRuntimeClient client;
  final bool Function() isCurrent;
  @override
  State<_NestedGitPatchScreen> createState() => _NestedGitPatchScreenState();
}

class _NestedGitPatchScreenState extends State<_NestedGitPatchScreen> {
  MobileWorkspaceFileDiff? _patch;
  Timer? _guard;
  bool _retired = false;
  bool _loading = true;
  String? _error;
  bool get _current => mounted && !_retired && widget.isCurrent();
  @override
  void initState() {
    super.initState();
    _guard = Timer.periodic(const Duration(milliseconds: 400), (_) {
      if (mounted && !_retired && !widget.isCurrent()) {
        setState(() {
          _retired = true;
          _loading = false;
          _patch = null;
          _error = 'Repository scope changed. Return to Source Control.';
        });
        _guard?.cancel();
      }
    });
    unawaited(_load());
  }

  @override
  void dispose() {
    _guard?.cancel();
    super.dispose();
  }

  Future<void> _load() async {
    try {
      final patch = await widget.client.loadNestedGitPatch(
        widget.scope,
        widget.entry.relativePath,
        widget.area,
      );
      if (!_current) return;
      if (patch.relativePath != widget.entry.relativePath ||
          patch.area != widget.area.name ||
          patch.fullContext) {
        throw const FormatException('Unexpected Git patch');
      }
      setState(() => _patch = patch);
    } on Object {
      if (_current) {
        setState(
          () => _error =
              'Change unavailable. Return to Source Control and refresh.',
        );
      }
    } finally {
      if (_current) setState(() => _loading = false);
    }
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(
      title: Text(widget.entry.relativePath, overflow: TextOverflow.ellipsis),
    ),
    body: SafeArea(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.all(12),
            child: Text(
              '/${widget.scope.gitRoot} · ${mobileText(context, widget.area.label)}',
              maxLines: 3,
              overflow: TextOverflow.ellipsis,
            ),
          ),
          Expanded(
            child: _loading
                ? const Center(child: CircularProgressIndicator())
                : _error != null
                ? Center(
                    child: Padding(
                      padding: const EdgeInsets.all(16),
                      child: MobileText(_error!),
                    ),
                  )
                : _current && _patch != null
                ? MobileGitPatchView(
                    patch: _patch!.patch,
                    truncated: _patch!.truncated,
                    emptyMessage: mobileText(
                      context,
                      'No patch in this change area.',
                    ),
                  )
                : const Center(
                    child: MobileText('Repository scope unavailable.'),
                  ),
          ),
        ],
      ),
    ),
  );
}
