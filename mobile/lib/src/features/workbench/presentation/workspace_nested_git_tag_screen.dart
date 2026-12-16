import 'dart:async';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_nested_git_history_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_nested_git_remote_tag_screen.dart';
import 'package:flutter/material.dart';

class WorkspaceNestedGitTagScreen extends StatefulWidget {
  const WorkspaceNestedGitTagScreen({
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
  State<WorkspaceNestedGitTagScreen> createState() =>
      _WorkspaceNestedGitTagScreenState();
}

class _WorkspaceNestedGitTagScreenState
    extends State<WorkspaceNestedGitTagScreen> {
  MobileNestedGitTagCatalog? _catalog;
  Timer? _guard;
  bool _retired = false, _busy = false, _applying = false, _interacting = false;
  String? _error, _notice;
  String _query = '';
  bool get _current => mounted && !_retired && widget.isCurrent();
  bool get _writable =>
      _current && !_busy && widget.allowWrites && _catalog?.canMutate == true;

  @override
  void initState() {
    super.initState();
    _guard = Timer.periodic(const Duration(milliseconds: 400), (_) {
      if (!mounted || _retired || widget.isCurrent()) return;
      setState(() {
        _retired = true;
        _catalog = null;
        _busy = false;
        _applying = false;
        _interacting = false;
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
    bool keepNotice = false,
  }) async {
    if (!_current || _busy) return;
    setState(() {
      _busy = true;
      _catalog = null;
      _error = null;
      if (!keepNotice) _notice = null;
    });
    try {
      final scope = refreshScope
          ? await widget.client.loadNestedGitScope(
              widget.scope.workspaceId,
              widget.scope.gitRoot,
            )
          : widget.scope;
      if (!_current) return;
      if (scope.workspaceId != widget.scope.workspaceId ||
          scope.gitRoot != widget.scope.gitRoot ||
          scope.localBranches?.headOid == null) {
        throw const FormatException('Unexpected repository scope.');
      }
      final anchor = await widget.client.loadNestedGitHistory(scope);
      if (!_current) return;
      if (!identical(anchor.scope, scope) || anchor.offset != 0) {
        throw const FormatException('Unexpected history anchor.');
      }
      final catalog = await widget.client.loadNestedGitTags(anchor);
      if (!_current) return;
      if (!identical(catalog.anchor, anchor)) {
        throw const FormatException('Unexpected tag catalog.');
      }
      setState(() => _catalog = catalog);
    } on Object {
      if (_current) {
        setState(
          () => _error =
              'Cannot verify local tags. Refresh or return to Source Control.',
        );
      }
    } finally {
      if (_current) setState(() => _busy = false);
    }
  }

  Future<void> _openRemoteTags(MobileNestedGitTagCatalog catalog) async {
    if (!_current ||
        _busy ||
        !identical(catalog, _catalog) ||
        !widget.client.supportsNestedGitRemoteTags) {
      return;
    }
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => WorkspaceNestedGitRemoteTagScreen(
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

  Future<void> _compare(
    MobileNestedGitTagCatalog catalog,
    MobileNestedGitTag tag,
  ) async {
    if (!_current || _busy || !identical(catalog, _catalog)) return;
    final selection = MobileNestedGitRevisionSelection.tag(catalog, tag);
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => WorkspaceNestedGitRevisionScreen(
          selection: selection,
          client: widget.client,
          isCurrent: () => _current && identical(catalog, _catalog),
        ),
      ),
    );
    if (_current) await _load();
  }

  Future<MobileNestedGitTagSelection?> _createSelection(
    MobileNestedGitTagCatalog catalog,
  ) {
    var name = '', message = '';
    var annotated = false;
    var commit = catalog.anchor.items.first;
    return showDialog<MobileNestedGitTagSelection>(
      context: context,
      builder: (dialogContext) => StatefulBuilder(
        builder: (context, setDialogState) {
          final selection = MobileNestedGitTagSelection.create(
            catalog,
            name,
            commit,
            message: annotated ? message : null,
          );
          return AlertDialog(
            title: const MobileText('Create local tag'),
            scrollable: true,
            content: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Text('/${catalog.anchor.scope.gitRoot}'),
                TextField(
                  key: const ValueKey('nested-tag-name'),
                  decoration: InputDecoration(
                    labelText: mobileText(context, 'Tag name'),
                    errorText: name.isNotEmpty && !validNestedGitTagName(name)
                        ? mobileText(context, 'Invalid tag name')
                        : null,
                  ),
                  onChanged: (value) => setDialogState(() => name = value),
                ),
                const SizedBox(height: 8),
                const MobileText('Commit (recent history)'),
                DropdownButton<MobileNestedGitCommit>(
                  key: const ValueKey('nested-tag-commit'),
                  isExpanded: true,
                  value: commit,
                  items: catalog.anchor.items
                      .map(
                        (item) => DropdownMenuItem(
                          value: item,
                          child: Text(
                            '${item.oid.substring(0, 8)} · ${item.summary}',
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                          ),
                        ),
                      )
                      .toList(),
                  onChanged: (value) {
                    if (value != null) setDialogState(() => commit = value);
                  },
                ),
                SwitchListTile(
                  contentPadding: EdgeInsets.zero,
                  key: const ValueKey('nested-tag-annotated'),
                  title: const MobileText('Annotated tag'),
                  value: annotated,
                  onChanged: (value) => setDialogState(() => annotated = value),
                ),
                if (annotated)
                  TextField(
                    key: const ValueKey('nested-tag-message'),
                    decoration: InputDecoration(
                      labelText: mobileText(context, 'Annotation (required)'),
                    ),
                    minLines: 2,
                    maxLines: 4,
                    onChanged: (value) => setDialogState(() => message = value),
                  ),
              ],
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(dialogContext),
                child: const MobileText('Cancel'),
              ),
              FilledButton(
                key: const ValueKey('nested-tag-create-review'),
                onPressed: selection != null
                    ? () => Navigator.pop(dialogContext, selection)
                    : null,
                child: const MobileText('Review'),
              ),
            ],
          );
        },
      ),
    );
  }

  Future<void> _mutate(
    MobileNestedGitTagCatalog catalog, {
    MobileNestedGitTag? tag,
  }) async {
    if (!_writable || !identical(catalog, _catalog)) return;
    setState(() {
      _busy = true;
      _interacting = tag == null;
      _notice = null;
    });
    var success = false;
    try {
      final selection = tag == null
          ? await _createSelection(catalog)
          : MobileNestedGitTagSelection.delete(catalog, tag);
      if (!_current || !identical(catalog, _catalog) || selection == null) {
        return;
      }
      if (!identical(selection.catalog, catalog)) {
        throw const FormatException('Unexpected tag selection.');
      }
      setState(() => _interacting = false);
      final review = await widget.client.reviewNestedGitTag(selection);
      if (!_current || !identical(catalog, _catalog)) return;
      if (!identical(review.selection, selection)) {
        throw const FormatException('Unexpected tag review.');
      }
      if (!mounted) return;
      final creating = selection.action == MobileNestedGitTagAction.create;
      setState(() => _interacting = true);
      final confirmed = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: Text(
            creating
                ? mobileText(context, 'Create local tag?')
                : mobileText(context, 'Delete local tag?'),
          ),
          scrollable: true,
          content: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            children: [
              Text('/${catalog.anchor.scope.gitRoot}'),
              Text(
                selection.name,
                style: Theme.of(context).textTheme.titleMedium,
              ),
              const MobileText('Commit OID'),
              SelectableText(selection.commitOid),
              if (selection.tagOid != null) ...[
                const MobileText('Tag object OID'),
                SelectableText(selection.tagOid!),
              ],
              if (creating) ...[
                Text(
                  selection.message == null
                      ? mobileText(context, 'Lightweight tag')
                      : mobileText(context, 'Annotated tag'),
                ),
                if (selection.message != null) Text(selection.message!),
              ],
              const SizedBox(height: 8),
              Text(
                creating
                    ? mobileText(
                        context,
                        'Create only this local tag. Existing tags, HEAD, staged changes and working files are preserved.',
                      )
                    : mobileText(
                        context,
                        'Delete only this local tag. The commit and working files remain. No remote tag is deleted.',
                      ),
              ),
            ],
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              key: const ValueKey('nested-tag-confirm'),
              style: creating
                  ? null
                  : FilledButton.styleFrom(
                      backgroundColor: Theme.of(context).colorScheme.error,
                      foregroundColor: Theme.of(context).colorScheme.onError,
                    ),
              onPressed: () => Navigator.pop(context, true),
              child: Text(
                creating
                    ? mobileText(context, 'Create')
                    : mobileText(context, 'Delete'),
              ),
            ),
          ],
        ),
      );
      if (!_current || !identical(catalog, _catalog) || confirmed != true) {
        return;
      }
      setState(() {
        _interacting = false;
        _applying = true;
      });
      await widget.client.applyNestedGitTag(review);
      if (!_current) return;
      success = true;
      setState(
        () => _notice = creating ? 'Local tag created.' : 'Local tag deleted.',
      );
    } on Object {
      if (_current) {
        setState(() {
          _catalog = null;
          _error = _applying
              ? 'Tag result unconfirmed. Refresh before retrying.'
              : 'Cannot review tag operation. Refresh repository state.';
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
    if (success && _current) await _load(keepNotice: true);
  }

  @override
  Widget build(BuildContext context) {
    final catalog = _catalog;
    final query = _query.trim().toLowerCase();
    final rows =
        catalog?.items
            .where(
              (tag) =>
                  tag.name.toLowerCase().contains(query) ||
                  tag.oid.contains(query) ||
                  tag.commitOid.contains(query) ||
                  tag.summary.toLowerCase().contains(query),
            )
            .toList() ??
        [];
    return PopScope(
      canPop: !_applying,
      child: Scaffold(
        appBar: AppBar(
          title: const MobileText('Git tags'),
          actions: [
            if (catalog != null && widget.client.supportsNestedGitRemoteTags)
              TextButton(
                key: const ValueKey('nested-tag-remote'),
                onPressed: _current && !_busy
                    ? () => _openRemoteTags(catalog)
                    : null,
                child: const MobileText('Remote'),
              ),
            IconButton(
              key: const ValueKey('nested-tag-refresh'),
              tooltip: mobileText(context, 'Refresh tags'),
              onPressed: _current && !_busy ? _load : null,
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
              : catalog == null
              ? const Center(child: CircularProgressIndicator())
              : Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Padding(
                      padding: const EdgeInsets.fromLTRB(12, 8, 12, 4),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          Text(
                            '/${catalog.anchor.scope.gitRoot}',
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                          ),
                          Text(
                            mobileText(
                              context,
                              '{count} local tags · HEAD {id}',
                              {
                                'count': catalog.items.length,
                                'id': catalog
                                    .anchor
                                    .scope
                                    .localBranches!
                                    .headOid!
                                    .substring(0, 8),
                              },
                            ),
                          ),
                          if (catalog.truncated || catalog.omitted > 0)
                            Text(
                              mobileText(
                                context,
                                'Some tags are omitted or truncated ({count} omitted). Use desktop for mutations.',
                                {'count': catalog.omitted},
                              ),
                            ),
                          if (!catalog.canMutate &&
                              !catalog.truncated &&
                              catalog.omitted == 0)
                            const MobileText(
                              'Tag changes unavailable in this Git state.',
                            ),
                          FilledButton.icon(
                            key: const ValueKey('nested-tag-create'),
                            onPressed: _writable
                                ? () => _mutate(catalog)
                                : null,
                            icon: const Icon(Icons.add),
                            label: const MobileText('Create tag'),
                          ),
                          TextField(
                            key: const ValueKey('nested-tag-search'),
                            enabled: !_busy,
                            decoration: InputDecoration(
                              prefixIcon: const Icon(Icons.search),
                              hintText: mobileText(
                                context,
                                'Search tag or OID',
                              ),
                            ),
                            onChanged: (value) =>
                                setState(() => _query = value),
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
                      child: rows.isEmpty
                          ? const Center(child: MobileText('No matching tags'))
                          : ListView.builder(
                              itemCount: rows.length,
                              itemBuilder: (context, index) {
                                final tag = rows[index];
                                return ListTile(
                                  key: ValueKey('nested-tag-${tag.name}'),
                                  leading: const Icon(Icons.sell_outlined),
                                  title: Text(
                                    tag.name,
                                    maxLines: 2,
                                    overflow: TextOverflow.ellipsis,
                                  ),
                                  subtitle: Text(
                                    '${tag.annotated ? mobileText(context, 'Annotated') : mobileText(context, 'Lightweight')} · ${tag.commitOid.substring(0, 12)}\n${tag.summary}',
                                    maxLines: 3,
                                    overflow: TextOverflow.ellipsis,
                                  ),
                                  onTap: _busy
                                      ? null
                                      : () => _compare(catalog, tag),
                                  trailing: IconButton(
                                    key: ValueKey(
                                      'nested-tag-delete-${tag.name}',
                                    ),
                                    tooltip: mobileText(
                                      context,
                                      'Delete local tag',
                                    ),
                                    onPressed: _writable
                                        ? () => _mutate(catalog, tag: tag)
                                        : null,
                                    icon: const Icon(Icons.delete_outline),
                                  ),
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
