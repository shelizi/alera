import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';

import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_text_field.dart';
import 'package:alera_mobile/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_stash_preview_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_stash_manager_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

class const WorkspaceGitStashScreen({
  super.key,
  required final String hostId,
  required final String workspaceId,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<WorkspaceGitStashScreen> createState() =>
      _WorkspaceGitStashScreenState();
}

class _WorkspaceGitStashScreenState
    extends ConsumerState<WorkspaceGitStashScreen> {
  final _message = TextEditingController();
  MobileGitStashState? _state;
  String? _notice;
  bool _busy = true;
  bool _confirming = false;
  bool _previewSupported = false;
  bool _manageSupported = false;
  bool _managing = false;

  Future<void> _openManager() async {
    if (_busy || _confirming || _managing || _state == null) return;
    setState(() => _managing = true);
    FocusManager.instance.primaryFocus?.unfocus();
    try {
      await Navigator.of(context).push<void>(
        MaterialPageRoute(
          builder: (_) => WorkspaceGitStashManagerScreen(
            hostId: widget.hostId,
            workspaceId: widget.workspaceId,
          ),
        ),
      );
      if (mounted) await _refresh();
    } finally {
      if (mounted) setState(() => _managing = false);
    }
  }

  @override
  void initState() {
    super.initState();
    unawaited(_refresh());
  }

  @override
  void dispose() {
    _message.dispose();
    super.dispose();
  }

  Future<MobileWorkspaceGitStashClient> _client() async {
    final client = await ref.read(
      workspaceClientProvider(widget.hostId).future,
    );
    if (client is! MobileWorkspaceGitStashClient ||
        !(client as MobileWorkspaceGitStashClient).supportsWorkspaceGitStash) {
      throw UnsupportedError('Update the Host for Git stash.');
    }
    return client as MobileWorkspaceGitStashClient;
  }

  Future<void> _refresh() async {
    setState(() {
      _busy = true;
      _state = null;
      _notice = null;
      _previewSupported = false;
      _manageSupported = false;
    });
    try {
      final client = await _client();
      final state = await client.loadWorkspaceGitStashes(widget.workspaceId);
      if (mounted) {
        setState(() {
          _state = state;
          _previewSupported =
              client is MobileWorkspaceGitStashPreviewClient &&
              (client as MobileWorkspaceGitStashPreviewClient)
                  .supportsWorkspaceGitStashPreview;
          _manageSupported =
              client is MobileWorkspaceGitStashManageClient &&
              (client as MobileWorkspaceGitStashManageClient)
                  .supportsWorkspaceGitStashManage;
        });
      }
    } on Object {
      if (mounted) {
        setState(
          () => _notice = 'Could not load stashes. Reconnect or refresh.',
        );
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _preview(MobileGitStashItem item) async {
    if (_busy || _confirming || !_previewSupported) return;
    final workspaceId = widget.workspaceId;
    await Navigator.of(context).push<void>(
      MaterialPageRoute<void>(
        builder: (_) => WorkspaceGitStashPreviewScreen(
          workspaceId: workspaceId,
          item: item,
          load: () async {
            final client = await _client();
            if (client is! MobileWorkspaceGitStashPreviewClient) {
              throw UnsupportedError('Update the Host for stash preview.');
            }
            return (client as MobileWorkspaceGitStashPreviewClient)
                .previewWorkspaceGitStash(workspaceId, item.oid);
          },
        ),
      ),
    );
  }

  Future<void> _mutate({String? oid}) async {
    final state = _state;
    final save = oid == null;
    final message = _message.text.trim();
    if (_busy ||
        _confirming ||
        state == null ||
        !state.canMutate ||
        (save
            ? !state.trackedChanges || utf8.encode(message).length > 512
            : state.trackedChanges)) {
      return;
    }
    setState(() => _confirming = true);
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (_) => AleraConfirmDialog(
        title: mobileText(
          context,
          save ? 'Stash tracked changes?' : 'Apply selected stash?',
        ),
        message: save
            ? mobileText(
                context,
                'Save current tracked staged and unstaged changes, then clean those changes from this worktree. Untracked files are kept.',
              )
            : mobileText(
                context,
                'Restore stash {sha} and its staged state into this worktree. The original stash is kept. Conflicts may need Git review.',
                {'sha': oid.substring(0, 8)},
              ),
        confirmLabel: mobileText(context, save ? 'Stash' : 'Apply'),
        cancelLabel: mobileText(context, 'Cancel'),
      ),
    );
    if (!mounted) return;
    setState(() => _confirming = false);
    if (confirmed != true) return;
    setState(() {
      _busy = true;
      _notice = null;
    });
    try {
      final client = await _client();
      final result = save
          ? await client.saveWorkspaceGitStash(state, message)
          : await client.applyWorkspaceGitStash(state, oid);
      if (mounted) {
        setState(() {
          _state = result;
          _notice = save
              ? 'Tracked changes saved'
              : 'Stash applied; original retained';
          if (save) _message.clear();
        });
      }
    } on Object {
      if (mounted) {
        setState(() {
          _state = null;
          _notice = 'Operation not confirmed. Review Git status and refresh stash list before retrying.';
        });
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _manage(MobileGitStashItem item, {required bool pop}) async {
    final state = _state;
    if (_busy ||
        _confirming ||
        !_manageSupported ||
        state == null ||
        !state.canMutate ||
        (pop && state.trackedChanges) ||
        state.items.where((entry) => entry.oid == item.oid).length != 1) {
      return;
    }
    setState(() => _confirming = true);
    final approved = await showDialog<bool>(
      context: context,
      builder: (_) => AleraConfirmDialog(
        title: mobileText(
          context,
          pop ? 'Pop selected stash?' : 'Drop selected stash?',
        ),
        message: pop
            ? mobileText(
                context,
                'Restore stash {sha} and its staged state, then remove the saved stash only if applying succeeds. Conflicts may require Git review.',
                {'sha': item.oid.substring(0, 8)},
              )
            : mobileText(
                context,
                'Permanently remove stash {sha} from the shared stash list? Working files and the index will not be changed.',
                {'sha': item.oid.substring(0, 8)},
              ),
        confirmLabel: mobileText(context, pop ? 'Pop' : 'Drop'),
        cancelLabel: mobileText(context, 'Cancel'),
      ),
    );
    if (!mounted) return;
    setState(() => _confirming = false);
    if (approved != true) return;
    setState(() {
      _busy = true;
      _notice = null;
    });
    try {
      final client = await _client();
      if (client is! MobileWorkspaceGitStashManageClient) {
        throw UnsupportedError('Update the Host for stash management.');
      }
      final manager = client as MobileWorkspaceGitStashManageClient;
      final result = pop
          ? await manager.popWorkspaceGitStash(state, item.oid)
          : MobileGitStashPopResult(
              state: await manager.dropWorkspaceGitStash(state, item.oid),
              dropConfirmed: true,
            );
      if (mounted) {
        setState(() {
          _state = result.state;
          _notice = !result.dropConfirmed
              ? 'Stash applied, but removal not confirmed. Review the refreshed list and Git status before retrying.'
              : pop
              ? 'Stash popped'
              : 'Stash dropped';
        });
      }
    } on Object {
      if (mounted) {
        setState(() {
          _state = null;
          _notice = 'Operation not confirmed. Review Git status and refresh stash list before retrying.';
        });
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final state = _state;
    final ready = !_busy && !_confirming && state?.canMutate == true;
    return Scaffold(
      appBar: AppBar(
        title: const MobileText('Git Stash'),
        actions: [
          IconButton(
            tooltip: mobileText(context, 'Manage stashes'),
            icon: const Icon(Icons.manage_search),
            onPressed: _busy || _confirming || _managing || _state == null
                ? null
                : _openManager,
          ),
          IconButton(
            tooltip: mobileText(context, 'Refresh stashes'),
            onPressed: _busy || _confirming ? null : _refresh,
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
                  if (_notice != null) MobileText(_notice!),
                  if (state != null) ...[
                    Text(
                      state.branch ??
                          mobileText(context, 'Detached or unborn HEAD'),
                      style: Theme.of(context).textTheme.titleMedium,
                    ),
                    const MobileText(
                      'Stashes are shared across worktrees in this repository. Untracked files are not included.',
                    ),
                    if (state.operationInProgress)
                      const MobileText(
                        'Finish the current Git operation first.',
                      ),
                    const SizedBox(height: AleraTokens.space12),
                    AleraTextField(
                      controller: _message,
                      labelText: mobileText(
                        context,
                        'Stash description (optional)',
                      ),
                      enabled: ready,
                      onChanged: (_) => setState(() {}),
                    ),
                    FilledButton.icon(
                      onPressed:
                          ready &&
                              state.trackedChanges &&
                              utf8.encode(_message.text).length <= 512
                          ? () => _mutate()
                          : null,
                      icon: const Icon(Icons.inventory_2_outlined),
                      label: const MobileText('Stash tracked changes'),
                    ),
                    const SizedBox(height: AleraTokens.space12),
                    if (state.truncated)
                      const MobileText('Showing the first 100 stashes.'),
                    Text(
                      mobileText(context, 'Saved stashes ({count})', {
                        'count': state.items.length,
                      }),
                      style: Theme.of(context).textTheme.titleSmall,
                    ),
                    if (state.items.isEmpty)
                      const MobileText('No saved stashes.'),
                    if (state.trackedChanges)
                      const MobileText(
                        'Save or commit tracked changes before applying another stash.',
                      ),
                    for (final item in state.items)
                      ListTile(
                        title: Text(
                          item.message,
                          maxLines: 2,
                          overflow: TextOverflow.ellipsis,
                        ),
                        subtitle: Text(item.oid.substring(0, 8)),
                        onTap: _previewSupported && !_busy && !_confirming
                            ? () => _preview(item)
                            : null,
                        trailing: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            if (_previewSupported)
                              IconButton(
                                tooltip: mobileText(
                                  context,
                                  'Preview stash diff',
                                ),
                                onPressed: _busy || _confirming
                                    ? null
                                    : () => _preview(item),
                                icon: const Icon(Icons.difference_outlined),
                              ),
                            TextButton(
                              onPressed: ready && !state.trackedChanges
                                  ? () => _mutate(oid: item.oid)
                                  : null,
                              child: const MobileText('Apply'),
                            ),
                            if (_manageSupported)
                              PopupMenuButton<bool>(
                                tooltip: mobileText(
                                  context,
                                  'More stash actions',
                                ),
                                enabled:
                                    ready &&
                                    state.items
                                            .where(
                                              (entry) => entry.oid == item.oid,
                                            )
                                            .length ==
                                        1,
                                onSelected: (pop) => _manage(item, pop: pop),
                                itemBuilder: (_) => [
                                  PopupMenuItem<bool>(
                                    value: true,
                                    enabled: !state.trackedChanges,
                                    child: const MobileText('Pop'),
                                  ),
                                  const PopupMenuItem<bool>(
                                    value: false,
                                    child: MobileText('Drop'),
                                  ),
                                ],
                              ),
                          ],
                        ),
                      ),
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
