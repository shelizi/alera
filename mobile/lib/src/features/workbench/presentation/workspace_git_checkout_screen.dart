import 'dart:async';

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
        _notice = action == MobileGitCheckoutAction.save
            ? 'Saved detached commit to $name.'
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
          title: const Text('Checkout commit'),
          actions: [
            IconButton(
              tooltip: 'Refresh checkout',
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
                  child: Text(_notice!),
                ),
              if (!busy && state == null)
                FilledButton.icon(
                  onPressed: _reload,
                  icon: const Icon(Icons.refresh),
                  label: const Text('Refresh checkout state'),
                ),
              if (state != null) ...[
                Text(
                  state.detached ? 'Detached HEAD' : 'Attached branch',
                  style: Theme.of(context).textTheme.titleLarge,
                ),
                const SizedBox(height: 12),
                Text('Registered branch: ${state.registeredBranch}'),
                const SizedBox(height: 6),
                SelectableText('Current HEAD: ${state.headOid}'),
                const SizedBox(height: 6),
                SelectableText('Registered branch tip: ${state.registeredOid}'),
                const SizedBox(height: 12),
                const Text(
                  'The original branch, Workspace, Terminal and Agent tabs remain registered. Checking out a commit changes the files in this worktree.',
                ),
                if (!state.clean)
                  const Padding(
                    padding: EdgeInsets.only(top: 12),
                    child: Text(
                      'Commit or stash changes and finish any in-progress Git operation first.',
                    ),
                  ),
                if (state.detached && !state.retained) ...[
                  const SizedBox(height: 12),
                  const Text(
                    'This detached commit is not saved to a local branch or tag. Save it before leaving Detached HEAD.',
                  ),
                  TextField(
                    controller: _name,
                    enabled: !busy,
                    onChanged: (_) => setState(() {}),
                    decoration: const InputDecoration(
                      labelText: 'New branch name',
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
                    label: const Text('Save detached commit as branch'),
                  ),
                ],
                if (state.detached) ...[
                  const SizedBox(height: 16),
                  if (!state.branchAvailable)
                    const Text(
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
                    label: Text('Return to ${state.registeredBranch}'),
                  ),
                ],
                if (canDetach) ...[
                  const SizedBox(height: 16),
                  const Divider(),
                  const SizedBox(height: 8),
                  Text(
                    widget.targetLabel?.isNotEmpty == true
                        ? widget.targetLabel!
                        : 'Selected commit',
                    style: Theme.of(context).textTheme.titleMedium,
                  ),
                  SelectableText(target),
                  const SizedBox(height: 12),
                  const Text(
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
                    label: const Text('Checkout commit (Detached HEAD)'),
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
