import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_branch_management.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_integration.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_creation_result.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/deferred_workspace_setup_launcher.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_history_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_archive_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

enum MobileGitRefMode { tags, branch, worktree }

/// Ref-only operations never change the selected checkout. A new managed
/// worktree is created by Host directly at the reviewed immutable commit.
class WorkspaceGitRefsScreen extends ConsumerStatefulWidget {
  const WorkspaceGitRefsScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
    this.mode = MobileGitRefMode.tags,
    this.targetOid,
    this.targetLabel,
    this.sourceTag,
    this.sourceTagWorkspace,
  });
  final String hostId;
  final String workspaceId;
  final MobileGitRefMode mode;
  final String? targetOid;
  final String? targetLabel;
  final MobileGitSelectedTag? sourceTag;
  final MobileGitIntegrationState? sourceTagWorkspace;

  @override
  ConsumerState<WorkspaceGitRefsScreen> createState() =>
      _WorkspaceGitRefsScreenState();
}

class _WorkspaceGitRefsScreenState
    extends ConsumerState<WorkspaceGitRefsScreen> {
  final _name = TextEditingController();
  final _message = TextEditingController();
  final _search = TextEditingController();
  MobileRuntimeClient? _connection;
  MobileGitIntegrationState? _state;
  WorkspaceCreationResult? _creation;
  bool _loading = true;
  bool _writing = false;
  bool _completed = false;
  bool _annotated = false;
  bool _showCreate = false;
  String? _notice;
  String? _remote;

  bool get _tags => widget.mode == MobileGitRefMode.tags;
  bool get _busy => _loading || _writing;
  String get _title => switch (widget.mode) {
    MobileGitRefMode.tags => 'Git tags',
    MobileGitRefMode.branch => 'Create branch',
    MobileGitRefMode.worktree => 'Create worktree',
  };
  String get _createLabel => _tags ? 'Create tag' : _title;
  bool _current(MobileRuntimeClient client) =>
      mounted &&
      identical(
        ref.read(hostConnectionControllerProvider(widget.hostId)).value,
        client,
      );

  @override
  void initState() {
    super.initState();
    _showCreate = !_tags || widget.targetOid != null;
    final tagName = widget.sourceTag?.name;
    if (tagName != null && validMobileLocalBranchName(tagName)) {
      _name.text = tagName;
    }
    _load();
  }

  @override
  void dispose() {
    _name.dispose();
    _message.dispose();
    _search.dispose();
    super.dispose();
  }

  bool _matchesSourceTag(MobileGitIntegrationState state) {
    final selected = widget.sourceTag;
    if (selected == null) return true;
    return widget.mode == MobileGitRefMode.worktree &&
        widget.targetOid == selected.commitOid &&
        widget.sourceTagWorkspace?.sameWorkspace(state) == true &&
        state.tags?.items.any(
          (tag) =>
              tag.name == selected.name &&
              tag.objectOid == selected.objectOid &&
              tag.commitOid == selected.commitOid,
        ) == true;
  }

  Future<void> _load() async {
    if (_writing) return;
    setState(() {
      _loading = true;
      _state = null;
      _notice = null;
    });
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      if (!_current(client) || !client.supportsWorkspaceGitCommitActions) {
        throw StateError('Commit actions unavailable');
      }
      final state = _tags || widget.sourceTag != null
          ? await client.loadWorkspaceGitTags(widget.workspaceId)
          : await client.loadWorkspaceGitIntegration(widget.workspaceId);
      if (!_current(client) ||
          state.workspaceId != widget.workspaceId ||
          (_tags && state.tags == null) ||
          !_matchesSourceTag(state)) {
        throw StateError('Workspace changed');
      }
      setState(() {
        _connection = client;
        _state = state;
      });
    } on Object {
      if (mounted) {
        setState(
          () => _notice = widget.sourceTag == null
              ? 'Could not verify Git state. Refresh to retry.'
              : 'Tag or workspace changed. Go back and select the tag again.',
        );
      }
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  Future<bool> _confirm(String title, String description, String label) async {
    return await showDialog<bool>(
          context: context,
          builder: (context) => AlertDialog(
            title: Text(title),
            scrollable: true,
            content: Text(description),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(context, false),
                child: const Text('Cancel'),
              ),
              FilledButton(
                onPressed: () => Navigator.pop(context, true),
                child: Text(label),
              ),
            ],
          ),
        ) ??
        false;
  }

  bool _canCreate(MobileGitIntegrationState? state) {
    final target = widget.targetOid ?? state?.snapshot.headOid;
    return !_busy &&
        !_completed &&
        state != null &&
        state.snapshot.state == 'clean' &&
        _matchesSourceTag(state) &&
        target != null &&
        RegExp(r'^[0-9a-f]{40}$').hasMatch(target) &&
        validMobileLocalBranchName(_name.text) &&
        (!_tags || (!_annotated || _message.text.trim().isNotEmpty)) &&
        (!_tags || !state.tags!.items.any((item) => item.name == _name.text));
  }

  Future<void> _create() async {
    final state = _state;
    final client = _connection;
    if (!_canCreate(state) ||
        state == null ||
        client == null ||
        !_current(client)) {
      return;
    }
    final name = _name.text;
    final target = widget.targetOid ?? state.snapshot.headOid;
    final message = _annotated ? _message.text : null;
    final sourceTag = widget.sourceTag;
    if (!await _confirm(
      '$_createLabel?',
      '$name\n\n'
          '${sourceTag == null ? '' : 'Tag: ${sourceTag.name}\n\n'}'
          'Commit: $target\n\n'
          '${widget.mode == MobileGitRefMode.worktree ? 'Create a new managed worktree and branch at this commit.' : 'Create the local Git ref without changing the current checkout.'}',
      _createLabel,
    )) {
      return;
    }
    if (!_current(client) || !identical(state, _state) || _busy) return;
    setState(() {
      _writing = true;
      _notice = null;
    });
    try {
      if (widget.mode == MobileGitRefMode.worktree) {
        if (sourceTag != null) {
          final fresh = await client.loadWorkspaceGitTags(widget.workspaceId);
          if (!_current(client) ||
              !identical(state, _state) ||
              !state.sameWorkspace(fresh) ||
              fresh.snapshot.state != 'clean' ||
              !_matchesSourceTag(fresh)) {
            if (mounted) {
              setState(() {
                _state = null;
                _notice = 'Tag or workspace changed. Go back and select the tag again.';
              });
            }
            return;
          }
        }
        var result = await client.createManagedWorkspaceAtCommit(
          projectId: state.projectId,
          branch: name,
          commitOid: target,
        );
        if (!_current(client)) throw StateError('Connection changed');
        if (result.hasDeferredSetup) {
          result = await launchDeferredWorkspaceSetup(client, result);
        }
        if (!_current(client)) throw StateError('Connection changed');
        ref.invalidate(workspaceListControllerProvider(widget.hostId));
        setState(() {
          _creation = result;
          _completed = true;
          _notice = result.hasSetupWarnings
              ? 'Worktree created with setup warnings.'
              : 'Worktree created at the selected commit.';
        });
      } else {
        final action = _tags
            ? MobileGitIntegrationAction.createTag
            : MobileGitIntegrationAction.createBranchAtCommit;
        final result = await client.integrateWorkspaceGit(state, action, {
          'name': name,
          'targetOid': target,
          'message': ?message,
        });
        if (!_current(client) ||
            !state.sameWorkspace(result) ||
            result.action != action.name ||
            result.outcome != 'completed' ||
            result.refReceipt?.name != name ||
            result.refReceipt?.targetOid != target ||
            (_tags && result.tags == null)) {
          throw StateError('Ref creation not confirmed');
        }
        setState(() {
          _state = result;
          _completed = !_tags;
          _notice = _tags
              ? 'Created tag $name.'
              : 'Created branch $name. Current checkout unchanged.';
          if (_tags) {
            _name.clear();
            _message.clear();
            _annotated = false;
            _showCreate = false;
            _search.clear();
          }
        });
      }
    } on Object {
      if (mounted) {
        if (widget.mode == MobileGitRefMode.worktree) {
          ref.invalidate(workspaceListControllerProvider(widget.hostId));
        }
        setState(() {
          _state = null;
          // Unknown create results require reopening the selected commit or
          // checking the workspace list. Never silently repeat creation.
          _completed = !_tags;
          _notice = 'Creation not confirmed. Refresh Git state and check existing refs or workspaces before retrying.';
        });
      }
    } finally {
      if (mounted) setState(() => _writing = false);
    }
  }

  Future<void> _delete(MobileGitTag tag) async {
    final client = _connection;
    final state = _state;
    if (_busy ||
        client == null ||
        state == null ||
        !_current(client) ||
        state.snapshot.state != 'clean') {
      return;
    }
    if (!await _confirm(
      'Delete local tag?',
      '${tag.name}\n\nObject: ${tag.objectOid}\n\nThis does not delete a remote tag or change any commit.',
      'Delete tag',
    )) {
      return;
    }
    if (!_current(client) || !identical(state, _state) || _busy) return;
    setState(() {
      _writing = true;
      _notice = null;
    });
    try {
      final result = await client.integrateWorkspaceGit(
        state,
        MobileGitIntegrationAction.deleteTag,
        {'name': tag.name, 'objectOid': tag.objectOid},
      );
      if (!_current(client) ||
          !state.sameWorkspace(result) ||
          result.action != 'deleteTag' ||
          result.outcome != 'completed' ||
          result.refReceipt?.name != tag.name ||
          result.refReceipt?.objectOid != tag.objectOid ||
          result.tags == null ||
          result.tags!.items.any((item) => item.name == tag.name)) {
        throw StateError('Tag deletion not confirmed');
      }
      setState(() {
        _state = result;
        _notice = 'Deleted local tag ${tag.name}.';
      });
    } on Object {
      if (mounted) {
        setState(() {
          _state = null;
          _notice = 'Tag deletion not confirmed. Refresh tags before retrying.';
        });
      }
    } finally {
      if (mounted) setState(() => _writing = false);
    }
  }

  MobileGitSelectedTag _selectedTag(MobileGitTag tag) => MobileGitSelectedTag(
    name: tag.name,
    objectOid: tag.objectOid,
    commitOid: tag.commitOid!,
  );

  Future<void> _browseTag(MobileGitTag tag) async {
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => WorkspaceGitHistoryScreen(
          hostId: widget.hostId,
          workspaceId: widget.workspaceId,
          workspaceName: tag.name,
          initialScope: MobileGitBranchScope.all,
          initialTag: _selectedTag(tag),
        ),
      ),
    );
    if (mounted) await _load();
  }

  Future<void> _openTagWorktree(MobileGitTag tag) async {
    final state = _state;
    final client = _connection;
    if (_busy ||
        state == null ||
        client == null ||
        !_current(client) ||
        !client.supportsWorkspaceGitCommitActions ||
        state.snapshot.state != 'clean' ||
        tag.commitOid == null ||
        !identical(
          state.tags?.items.where((item) => item.name == tag.name).singleOrNull,
          tag,
        )) {
      return;
    }
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => WorkspaceGitRefsScreen(
          hostId: widget.hostId,
          workspaceId: widget.workspaceId,
          mode: MobileGitRefMode.worktree,
          targetOid: tag.commitOid,
          targetLabel: 'Tag: ${tag.name}',
          sourceTag: _selectedTag(tag),
          sourceTagWorkspace: state,
        ),
      ),
    );
    if (mounted) await _load();
  }

  Future<void> _exportTag(MobileGitTag tag) async {
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => WorkspaceGitArchiveScreen(
          hostId: widget.hostId,
          workspaceId: widget.workspaceId,
          targetOid: tag.commitOid!,
          targetLabel: tag.name,
          tag: _selectedTag(tag),
        ),
      ),
    );
  }

  String? _selectedRemote(MobileGitTagCatalog? catalog) {
    final remotes = catalog?.remotes ?? const <String>[];
    if (remotes.isEmpty) return null;
    return remotes.contains(_remote)
        ? _remote
        : remotes.contains('origin')
        ? 'origin'
        : remotes.first;
  }

  Future<void> _transferTags({MobileGitTag? tag}) async {
    final state = _state;
    final client = _connection;
    final remote = _selectedRemote(state?.tags);
    if (_busy ||
        client == null ||
        state == null ||
        remote == null ||
        !_current(client) ||
        !client.supportsWorkspaceGitHistoryMutate ||
        state.snapshot.state != 'clean') {
      return;
    }
    final push = tag != null;
    final label = push ? 'Push tag' : 'Fetch tags';
    final description = push
        ? 'Push ${tag.name} to $remote.\n\nObject: ${tag.objectOid}\n\nExisting different remote tags will not be overwritten.'
        : 'Fetch tags from $remote. Existing different local tags will not be overwritten or pruned. No branches are fetched.';
    if (!await _confirm('$label?', description, label)) return;
    if (!_current(client) ||
        !identical(state, _state) ||
        _busy ||
        _selectedRemote(state.tags) != remote) {
      return;
    }
    setState(() {
      _writing = true;
      _notice = null;
    });
    try {
      final action = push
          ? MobileGitIntegrationAction.pushTag
          : MobileGitIntegrationAction.fetchTags;
      final result = await client.integrateWorkspaceGit(state, action, {
        'remote': remote,
        if (tag != null) 'name': tag.name,
        if (tag != null) 'objectOid': tag.objectOid,
      });
      if (!_current(client) ||
          !state.sameWorkspace(result) ||
          result.action != action.name ||
          result.outcome != 'completed' ||
          result.tags == null ||
          result.remote != remote ||
          result.tagName != tag?.name ||
          result.tagObjectOid != tag?.objectOid) {
        throw StateError('Tag transfer not confirmed');
      }
      setState(() {
        _state = result;
        _notice = push
            ? 'Pushed ${tag.name} to $remote.'
            : 'Fetched tags from $remote.';
      });
    } on Object {
      if (mounted) {
        setState(() {
          _state = null;
          _notice = 'Tag transfer not confirmed. Refresh Git tags and check the remote before retrying.';
        });
      }
    } finally {
      if (mounted) setState(() => _writing = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final client = ref
        .watch(hostConnectionControllerProvider(widget.hostId))
        .value;
    final state = identical(client, _connection) ? _state : null;
    final catalog = _tags ? state?.tags : null;
    final remote = _selectedRemote(catalog);
    final canTransfer =
        remote != null && client?.supportsWorkspaceGitHistoryMutate == true;
    final canBrowseTag = client?.supportsWorkspaceGitTagHistory == true;
    final canArchive = client?.supportsWorkspaceGitArchive == true;
    final target = widget.targetOid ?? state?.snapshot.headOid;
    final query = _search.text.trim().toLowerCase();
    final visible =
        catalog?.items
            .where(
              (tag) =>
                  tag.name.toLowerCase().contains(query) ||
                  tag.objectOid.contains(query) ||
                  (tag.commitOid?.contains(query) ?? false),
            )
            .toList() ??
        const <MobileGitTag>[];
    return PopScope(
      canPop: !_writing,
      child: Scaffold(
        appBar: AppBar(
          title: Text(_title),
          actions: [
            IconButton(
              tooltip: 'Refresh Git refs',
              onPressed: _busy ? null : _load,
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
                  child: Text(_notice!),
                ),
              if (_creation case final creation?) ...[
                ListTile(
                  contentPadding: EdgeInsets.zero,
                  title: Text(creation.workspace.name),
                  subtitle: Text(creation.workspace.path),
                ),
                FilledButton.icon(
                  onPressed: () => Navigator.of(context).push(
                    MaterialPageRoute<void>(
                      builder: (_) => WorkspaceTabsScreen(
                        hostId: widget.hostId,
                        workspace: creation.workspace,
                      ),
                    ),
                  ),
                  icon: const Icon(Icons.open_in_new),
                  label: const Text('Open worktree'),
                ),
              ],
              if (state != null) ...[
                Text('Current branch: ${state.snapshot.branch}'),
                if (state.snapshot.state != 'clean')
                  const Text(
                    'Finish the current Git operation before changing refs.',
                  ),
                if (_tags) ...[
                  const Text(
                    'Local Git tags. Deleting a tag here does not delete it from a remote.',
                  ),
                  if (canTransfer) ...[
                    DropdownButton<String>(
                      isExpanded: true,
                      value: remote,
                      items: [
                        for (final name in catalog!.remotes)
                          DropdownMenuItem(
                            value: name,
                            child: Text(name, overflow: TextOverflow.ellipsis),
                          ),
                      ],
                      onChanged: _busy
                          ? null
                          : (name) => setState(() => _remote = name),
                    ),
                    OutlinedButton.icon(
                      onPressed: _busy || state.snapshot.state != 'clean'
                          ? null
                          : () => _transferTags(),
                      icon: const Icon(Icons.download),
                      label: const Text('Fetch tags'),
                    ),
                  ],
                  OutlinedButton.icon(
                    onPressed: _busy
                        ? null
                        : () => setState(() => _showCreate = !_showCreate),
                    icon: Icon(_showCreate ? Icons.close : Icons.add),
                    label: Text(_showCreate ? 'Hide creation form' : 'New tag'),
                  ),
                ],
                if (_showCreate && !_completed && target != null) ...[
                  const SizedBox(height: 12),
                  Text('Target: ${widget.targetLabel ?? 'Current HEAD'}'),
                  SelectableText(target),
                  const SizedBox(height: 8),
                  TextField(
                    controller: _name,
                    enabled: !_busy,
                    onChanged: (_) => setState(() {}),
                    decoration: InputDecoration(
                      labelText: _tags ? 'Tag name' : 'Branch name',
                      border: const OutlineInputBorder(),
                      errorText:
                          _name.text.isNotEmpty &&
                              !validMobileLocalBranchName(_name.text)
                          ? 'Invalid Git name'
                          : null,
                    ),
                  ),
                  if (_tags) ...[
                    SwitchListTile(
                      contentPadding: EdgeInsets.zero,
                      title: const Text('Annotated tag'),
                      subtitle: const Text('Include a tag message'),
                      value: _annotated,
                      onChanged: _busy
                          ? null
                          : (value) => setState(() => _annotated = value),
                    ),
                    if (_annotated)
                      TextField(
                        controller: _message,
                        enabled: !_busy,
                        maxLines: 3,
                        onChanged: (_) => setState(() {}),
                        decoration: const InputDecoration(
                          labelText: 'Tag message',
                          border: OutlineInputBorder(),
                        ),
                      ),
                  ],
                  const SizedBox(height: 12),
                  FilledButton(
                    onPressed: _canCreate(state) ? _create : null,
                    child: Text(_createLabel),
                  ),
                ],
                if (catalog != null) ...[
                  const SizedBox(height: 12),
                  TextField(
                    controller: _search,
                    onChanged: (_) => setState(() {}),
                    decoration: const InputDecoration(
                      prefixIcon: Icon(Icons.search),
                      hintText: 'Find tag or commit',
                      border: OutlineInputBorder(),
                    ),
                  ),
                  Text(
                    '${visible.length} of ${catalog.items.length}${catalog.truncated ? '+' : ''} tags',
                  ),
                  if (catalog.truncated)
                    const Text(
                      'Showing a bounded tag list. Use desktop for tags outside this list.',
                    ),
                  if (visible.isEmpty)
                    const Padding(
                      padding: EdgeInsets.all(12),
                      child: Text('No matching tags'),
                    ),
                  for (final tag in visible)
                    ListTile(
                      key: ValueKey('git-tag-${tag.name}'),
                      contentPadding: EdgeInsets.zero,
                      leading: const Icon(Icons.sell_outlined),
                      title: Text(tag.name),
                      subtitle: Text(
                        '${tag.annotated ? 'Annotated' : 'Lightweight'} · ${tag.commitOid?.substring(0, 12) ?? 'Non-commit object'}',
                      ),
                      trailing: PopupMenuButton<String>(
                        enabled: !_busy,
                        tooltip: 'Actions for tag ${tag.name}',
                        onSelected: (value) async {
                          if (value == 'delete') {
                            await _delete(tag);
                          } else if (value == 'push') {
                            await _transferTags(tag: tag);
                          } else if (value == 'history') {
                            await _browseTag(tag);
                          } else if (value == 'archive') {
                            await _exportTag(tag);
                          } else if (value == 'worktree') {
                            await _openTagWorktree(tag);
                          } else {
                            await Clipboard.setData(
                              ClipboardData(
                                text: value == 'copyCommit'
                                    ? tag.commitOid!
                                    : tag.objectOid,
                              ),
                            );
                          }
                        },
                        itemBuilder: (_) => [
                          if (tag.commitOid != null && canBrowseTag)
                            const PopupMenuItem(
                              value: 'history',
                              child: Text('Browse tag history'),
                            ),
                          if (tag.commitOid != null &&
                              client?.supportsWorkspaceGitCommitActions == true)
                            PopupMenuItem(
                              value: 'worktree',
                              enabled: state.snapshot.state == 'clean',
                              child: const Text('Open in new worktree'),
                            ),
                          if (tag.commitOid != null && canArchive)
                            const PopupMenuItem(
                              value: 'archive',
                              child: Text('Export tag archive'),
                            ),
                          if (tag.commitOid != null)
                            const PopupMenuItem(
                              value: 'copyCommit',
                              child: Text('Copy commit ID'),
                            ),
                          const PopupMenuItem(
                            value: 'copyObject',
                            child: Text('Copy tag object ID'),
                          ),
                          if (canTransfer)
                            PopupMenuItem(
                              value: 'push',
                              enabled: state.snapshot.state == 'clean',
                              child: Text('Push tag to $remote'),
                            ),
                          PopupMenuItem(
                            value: 'delete',
                            enabled: state.snapshot.state == 'clean',
                            child: const Text('Delete local tag'),
                          ),
                        ],
                      ),
                    ),
                ],
              ] else if (!_loading && _notice == null)
                const Text('Connection changed. Refresh before continuing.'),
            ],
          ),
        ),
      ),
    );
  }
}
