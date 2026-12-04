import 'dart:async';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_dropdown_field.dart';
import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

class const WorkspaceGitSyncScreen({
  super.key,
  required final String hostId,
  required final String workspaceId,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<WorkspaceGitSyncScreen> createState() =>
      _WorkspaceGitSyncScreenState();
}

class _WorkspaceGitSyncScreenState
    extends ConsumerState<WorkspaceGitSyncScreen> {
  static final _logger = Logger('WorkspaceGitSyncScreen');
  MobileGitSyncState? _state;
  String? _remote;
  String? _error;
  String? _notice;
  bool _busy = true;
  bool _confirming = false;

  @override
  void initState() {
    super.initState();
    unawaited(_reload());
  }

  Future<MobileWorkspaceGitSyncClient> _client() async {
    final client = await ref.read(
      workspaceClientProvider(widget.hostId).future,
    );
    if (client is! MobileWorkspaceGitSyncClient ||
        !(client as MobileWorkspaceGitSyncClient).supportsWorkspaceGitSync) {
      throw UnsupportedError('Update the paired Host for Git synchronization.');
    }
    return client as MobileWorkspaceGitSyncClient;
  }

  void _apply(MobileGitSyncState state) {
    _state = state;
    if (_remote == null || !state.remotes.contains(_remote)) {
      _remote =
          state.upstream?.remote ??
          (state.remotes.contains('origin')
              ? 'origin'
              : state.remotes.firstOrNull);
    }
  }

  Future<void> _reload() async {
    setState(() {
      _busy = true;
      _state = null;
      _error = null;
      _notice = null;
    });
    try {
      final state = await (await _client()).loadWorkspaceGitSyncState(
        widget.workspaceId,
      );
      if (mounted) setState(() => _apply(state));
    } on Object catch (error, trace) {
      _logger.warning(
        'Git sync state unavailable (${error.runtimeType})',
        null,
        trace,
      );
      if (mounted) {
        setState(
          () =>
              _error = 'Cannot load remote state. Check the Host and refresh.',
        );
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _operate(
    MobileGitSyncAction action,
    String remote, {
    String? branch,
  }) async {
    final state = _state;
    if (_busy || _confirming || state == null) return;
    final target = branch == null ? remote : '$remote/$branch';
    final label = switch (action) {
      .fetch => 'Fetch',
      .pull => 'Pull',
      .push => state.upstream == null ? 'Publish' : 'Push',
      .setUpstream => 'Set upstream',
    };
    if (action != .fetch) {
      setState(() => _confirming = true);
      final detail = switch (action) {
        .pull =>
          'Fast-forward ${state.branch} from $target? Local changes and divergent history will not be overwritten.',
        .push =>
          'Send the reviewed commit ${state.headOid!.substring(0, 8)} to $target using the Host Git credentials? No force push.',
        .setUpstream =>
          'Track $target from ${state.branch}? This only changes branch tracking.',
        .fetch => '',
      };
      final approved = await showDialog<bool>(
        context: context,
        builder: (_) => AleraConfirmDialog(
          title: '$label?',
          message: detail,
          confirmLabel: label,
        ),
      );
      if (!mounted) return;
      setState(() => _confirming = false);
      if (approved != true) return;
    }
    setState(() {
      _busy = true;
      _error = null;
      _notice = null;
    });
    try {
      final result = await (await _client()).syncWorkspaceGit(
        state,
        action,
        remote: remote,
        remoteBranch: branch,
      );
      if (mounted) {
        setState(() {
          _apply(result);
          _notice = '$label completed';
        });
      }
    } on Object catch (error, trace) {
      _logger.warning(
        'Git sync not confirmed (${error.runtimeType})',
        null,
        trace,
      );
      if (mounted) {
        setState(() {
          _state = null;
          _error =
              '$label not confirmed. Refresh Git state before retrying; check local changes, remote and Host credentials.';
        });
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _chooseUpstream(MobileGitSyncState state) async {
    final target = await showModalBottomSheet<MobileGitSyncTarget>(
      context: context,
      isScrollControlled: true,
      builder: (_) => _UpstreamPicker(state: state),
    );
    if (!mounted || target == null) return;
    await _operate(.setUpstream, target.remote, branch: target.branch);
  }

  @override
  Widget build(BuildContext context) {
    final state = _state;
    final disabled = _busy || _confirming;
    final target = state?.upstream;
    final canBranch = !disabled && state?.canSyncBranch == true;
    return Scaffold(
      appBar: AppBar(
        title: const Text('Remote Sync'),
        actions: [
          IconButton(
            tooltip: 'Refresh remote state',
            onPressed: disabled ? null : _reload,
            icon: const Icon(Icons.refresh),
          ),
        ],
      ),
      body: SafeArea(
        child: Column(
          children: [
            if (_busy) const LinearProgressIndicator(),
            Expanded(
              child: ListView(
                padding: AleraTokens.contentPadding,
                children: [
                  if (_error != null)
                    Text(
                      _error!,
                      style: TextStyle(
                        color: Theme.of(context).colorScheme.error,
                      ),
                    ),
                  if (_notice != null) Text(_notice!),
                  if (state != null) ...[
                    ListTile(
                      contentPadding: EdgeInsets.zero,
                      leading: const Icon(Icons.account_tree_outlined),
                      title: Text(state.branch ?? 'Detached or unborn HEAD'),
                      subtitle: Text(
                        state.headOid?.substring(0, 8) ?? 'No commit',
                      ),
                    ),
                    ListTile(
                      contentPadding: EdgeInsets.zero,
                      title: Text(target?.label ?? 'No upstream'),
                      subtitle: const Text('Tracking branch'),
                      trailing: TextButton(
                        onPressed: canBranch && state.remoteBranches.isNotEmpty
                            ? () => _chooseUpstream(state)
                            : null,
                        child: const Text('Set upstream'),
                      ),
                    ),
                    Text(
                      state.ahead == null || state.behind == null
                          ? 'Ahead / behind unknown · fetch to update'
                          : '↑ ${state.ahead} ahead · ↓ ${state.behind} behind',
                    ),
                    const Text(
                      'Counts use the last fetched remote-tracking refs.',
                    ),
                    const SizedBox(height: AleraTokens.space12),
                    if (state.operationInProgress)
                      const Text(
                        'Finish the current Git operation before syncing this branch.',
                      ),
                    if (!state.clean)
                      const Text(
                        'Working tree has local changes. Commit or stash before pulling.',
                      ),
                    if (state.remotes.isEmpty)
                      const Text(
                        'No configured Git remotes. Add a remote on the Host.',
                      )
                    else ...[
                      AleraDropdownField<String>(
                        value: _remote,
                        labelText: 'Fetch / publish remote',
                        entries: [
                          for (final remote in state.remotes)
                            AleraDropdownFieldEntry(
                              value: remote,
                              label: remote,
                            ),
                        ],
                        onChanged: (value) {
                          if (!disabled) setState(() => _remote = value);
                        },
                      ),
                      const SizedBox(height: AleraTokens.space8),
                      OutlinedButton.icon(
                        onPressed: disabled || _remote == null
                            ? null
                            : () => _operate(.fetch, _remote!),
                        icon: const Icon(Icons.cloud_download_outlined),
                        label: const Text('Fetch'),
                      ),
                      FilledButton.icon(
                        onPressed: canBranch && state.clean && target != null
                            ? () => _operate(
                                .pull,
                                target.remote,
                                branch: target.branch,
                              )
                            : null,
                        icon: const Icon(Icons.download),
                        label: const Text('Pull (fast-forward only)'),
                      ),
                      FilledButton.icon(
                        onPressed:
                            canBranch && (target != null || _remote != null)
                            ? () => _operate(
                                .push,
                                target?.remote ?? _remote!,
                                branch: target?.branch ?? state.branch,
                              )
                            : null,
                        icon: const Icon(Icons.upload),
                        label: Text(target == null ? 'Publish branch' : 'Push'),
                      ),
                    ],
                  ],
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class const _UpstreamPicker({required final MobileGitSyncState state})
    extends StatefulWidget {
  @override
  State<_UpstreamPicker> createState() => _UpstreamPickerState();
}

class _UpstreamPickerState extends State<_UpstreamPicker> {
  String _query = '';
  @override
  Widget build(BuildContext context) {
    final items = widget.state.remoteBranches
        .where(
          (target) =>
              target.label.toLowerCase().contains(_query.toLowerCase().trim()),
        )
        .toList();
    return SafeArea(
      child: FractionallySizedBox(
        heightFactor: 0.8,
        child: Padding(
          padding: AleraTokens.contentPadding,
          child: Column(
            children: [
              Text(
                'Set upstream',
                style: Theme.of(context).textTheme.titleMedium,
              ),
              const SizedBox(height: AleraTokens.space8),
              AleraSearchField(
                hintText: 'Search remote branches',
                dense: true,
                onChanged: (value) => setState(() => _query = value),
              ),
              if (widget.state.remoteBranchesTruncated)
                const Text('Showing the first 512 remote branches.'),
              Expanded(
                child: ListView.builder(
                  itemCount: items.length,
                  itemBuilder: (context, index) {
                    final target = items[index];
                    return ListTile(
                      title: Text(target.label),
                      trailing: widget.state.upstream?.matches(target) == true
                          ? const Icon(Icons.check)
                          : null,
                      onTap: () => Navigator.of(context).pop(target),
                    );
                  },
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
