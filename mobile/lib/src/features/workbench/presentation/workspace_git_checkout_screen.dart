import 'dart:async';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_checkout.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_branch_management.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

class WorkspaceGitCheckoutScreen extends ConsumerStatefulWidget {
  const WorkspaceGitCheckoutScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
    this.targetOid,
    this.targetLabel,
  });
  final String hostId;
  final String workspaceId;
  final String? targetOid;
  final String? targetLabel;

  @override
  ConsumerState<WorkspaceGitCheckoutScreen> createState() =>
      _WorkspaceGitCheckoutScreenState();
}

class _WorkspaceGitCheckoutScreenState
    extends ConsumerState<WorkspaceGitCheckoutScreen> {
  MobileRuntimeClient? _connection;
  MobileGitCheckoutState? _state;
  bool _loading = true;
  bool _applying = false;
  String? _notice;
  String? _savedName;
  final _name = TextEditingController();

  @override
  void initState() {
    super.initState();
    unawaited(_reload());
  }

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  bool _current(MobileRuntimeClient connection) =>
      mounted &&
      identical(
        ref.read(hostConnectionControllerProvider(widget.hostId)).value,
        connection,
      );

  Future<void> _reload() async {
    if (!mounted || _applying) return;
    setState(() {
      _loading = true;
      _state = null;
      _notice = null;
    });
    try {
      final connection = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      if (!mounted) return;
      final result = await connection.loadWorkspaceGitCheckoutState(
        widget.workspaceId,
      );
      if (!_current(connection) || result.workspaceId != widget.workspaceId) {
        throw StateError('Workspace changed');
      }
      setState(() {
        _connection = connection;
        _state = result;
      });
    } on Object {
      if (mounted) {
        setState(
          () =>
              _notice = 'Cannot read the current checkout. Refresh from Host.',
        );
      }
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  Future<void> _apply(
    MobileGitCheckoutAction action,
    String oid, {
    String? name,
  }) async {
    final state = _state;
    final connection = _connection;
    if (_loading ||
        _applying ||
        state == null ||
        connection == null ||
        !_current(connection)) {
      return;
    }
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() {
      _applying = true;
      _notice = null;
    });
    try {
      final result = await connection.applyWorkspaceGitCheckout(
        state,
        action,
        oid,
        newBranch: name,
      );
      if (!mounted) return;
      if (!_current(connection) || !identical(_state, state)) {
        throw StateError('Connection changed');
      }
      setState(() {
        _state = result;
        _applying = false;
        _savedName = name;
        _notice = action == MobileGitCheckoutAction.save
            ? 'Saved detached commit to {name}.'
            : null;
      });
      if (action != MobileGitCheckoutAction.save) {
        Navigator.of(context).pop(true);
      }
    } on Object {
      if (mounted) {
        setState(() {
          _state = null;
          _notice =
              'Checkout operation not confirmed. Refresh before trying again.';
        });
      }
    } finally {
      if (mounted) setState(() => _applying = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final connection = ref
        .watch(hostConnectionControllerProvider(widget.hostId))
        .value;
    final state = identical(connection, _connection) ? _state : null;
    final busy = _loading || _applying;
    final name = _name.text.trim();
    final target = widget.targetOid;
    final canDetach =
        target != null && RegExp(r'^[0-9a-f]{40}$').hasMatch(target);
    return PopScope(
      canPop: !_applying,
      child: Scaffold(
        appBar: AppBar(
          title: const MobileText('Checkout commit'),
          actions: [
            IconButton(
              tooltip: mobileText(context, 'Refresh checkout'),
              onPressed: busy ? null : _reload,
              icon: const Icon(Icons.refresh),
            ),
          ],
        ),
        body: SafeArea(
          child: ListView(
            padding: const EdgeInsets.all(16),
            children: [
              if (_loading) const LinearProgressIndicator(),
              if (_notice != null)
                Padding(
                  padding: const EdgeInsets.only(bottom: 12),
                  child: MobileText(_notice!, values: {'name': _savedName}),
                ),
              if (!busy && state == null)
                FilledButton.icon(
                  onPressed: _reload,
                  icon: const Icon(Icons.refresh),
                  label: const MobileText('Refresh checkout state'),
                ),
              if (state != null) ...[
                Text(
                  state.detached
                      ? mobileText(context, 'Detached HEAD')
                      : mobileText(context, 'Attached branch'),
                  style: Theme.of(context).textTheme.titleLarge,
                ),
                const SizedBox(height: 12),
                Text(
                  mobileText(context, 'Registered branch: {name}', {
                    'name': state.registeredBranch,
                  }),
                ),
                const SizedBox(height: 6),
                SelectableText(
                  mobileText(context, 'Current HEAD: {id}', {
                    'id': state.headOid,
                  }),
                ),
                const SizedBox(height: 6),
                SelectableText(
                  mobileText(context, 'Registered branch tip: {id}', {
                    'id': state.registeredOid,
                  }),
                ),
                const SizedBox(height: 12),
                const MobileText(
                  'The original branch, Workspace, Terminal and Agent tabs remain registered. Checking out a commit changes the files in this worktree.',
                ),
                if (!state.clean)
                  const Padding(
                    padding: EdgeInsets.only(top: 12),
                    child: MobileText(
                      'Commit or stash changes and finish any in-progress Git operation first.',
                    ),
                  ),
                if (state.detached && !state.retained) ...[
                  const SizedBox(height: 12),
                  const MobileText(
                    'This detached commit is not saved to a local branch or tag. Save it before leaving Detached HEAD.',
                  ),
                  TextField(
                    controller: _name,
                    enabled: !busy,
                    onChanged: (_) => setState(() {}),
                    decoration: InputDecoration(
                      labelText: mobileText(context, 'New branch name'),
                      hintText: 'feature/saved-checkout',
                    ),
                  ),
                  const SizedBox(height: 8),
                  FilledButton.icon(
                    onPressed:
                        !busy &&
                            state.clean &&
                            validMobileLocalBranchName(name) &&
                            name != state.registeredBranch
                        ? () => _apply(
                            MobileGitCheckoutAction.save,
                            state.headOid,
                            name: name,
                          )
                        : null,
                    icon: const Icon(Icons.save_outlined),
                    label: const MobileText('Save detached commit as branch'),
                  ),
                ],
                if (state.detached) ...[
                  const SizedBox(height: 16),
                  if (!state.branchAvailable)
                    const MobileText(
                      'Original branch is currently owned by another worktree.',
                    ),
                  FilledButton.icon(
                    onPressed:
                        !busy &&
                            state.clean &&
                            state.retained &&
                            state.branchAvailable
                        ? () => _apply(
                            MobileGitCheckoutAction.restore,
                            state.registeredOid,
                          )
                        : null,
                    icon: const Icon(Icons.undo),
                    label: Text(
                      mobileText(context, 'Return to {branch}', {
                        'branch': state.registeredBranch,
                      }),
                    ),
                  ),
                ],
                if (canDetach) ...[
                  const SizedBox(height: 16),
                  const Divider(),
                  const SizedBox(height: 8),
                  Text(
                    widget.targetLabel?.isNotEmpty == true
                        ? widget.targetLabel!
                        : mobileText(context, 'Selected commit'),
                    style: Theme.of(context).textTheme.titleMedium,
                  ),
                  SelectableText(target),
                  const SizedBox(height: 12),
                  const MobileText(
                    'Checkout enters Detached HEAD. No branch pointer will be moved. If the commit is only on a remote-tracking ref, save it locally before returning.',
                  ),
                  const SizedBox(height: 12),
                  FilledButton.icon(
                    onPressed:
                        !busy &&
                            state.clean &&
                            state.retained &&
                            (!state.detached || state.headOid != target)
                        ? () => _apply(MobileGitCheckoutAction.detach, target)
                        : null,
                    icon: const Icon(Icons.commit),
                    label: const MobileText('Checkout commit (Detached HEAD)'),
                  ),
                ],
              ],
              if (_applying) const LinearProgressIndicator(),
            ],
          ),
        ),
      ),
    );
  }
}
