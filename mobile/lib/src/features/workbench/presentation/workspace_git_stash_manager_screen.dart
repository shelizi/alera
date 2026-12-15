import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';

import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_stash_selection.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_stash_preview_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// The shared repository stash list, with a reviewed subset selected by OID.
/// Search and preview are read-only; no automatic apply/pop or retry.
class WorkspaceGitStashManagerScreen extends ConsumerStatefulWidget {
  const WorkspaceGitStashManagerScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
  });
  final String hostId;
  final String workspaceId;

  @override
  ConsumerState<WorkspaceGitStashManagerScreen> createState() =>
      _WorkspaceGitStashManagerScreenState();
}

class _WorkspaceGitStashManagerScreenState
    extends ConsumerState<WorkspaceGitStashManagerScreen> {
  final _query = TextEditingController();
  final _selected = <String>{};
  MobileGitStashState? _state;
  MobileWorkspaceClient? _connection;
  String? _notice;
  bool _loading = true;
  bool _mutating = false;
  bool _confirming = false;
  bool _opening = false;
  int _requested = 0;
  int _confirmed = 0;

  bool get _busy => _loading || _mutating || _confirming || _opening;
  bool _current(MobileWorkspaceClient client) =>
      mounted &&
      identical(
        ref.read(workspaceClientProvider(widget.hostId)).asData?.value,
        client,
      );

  @override
  void initState() {
    super.initState();
    unawaited(_reload());
  }

  @override
  void dispose() {
    _query.dispose();
    super.dispose();
  }

  Future<void> _reload() async {
    setState(() {
      _loading = true;
      _state = null;
      _connection = null;
      _notice = null;
      _selected.clear();
    });
    try {
      final connection = await ref.read(
        workspaceClientProvider(widget.hostId).future,
      );
      if (!_current(connection) ||
          connection is! MobileWorkspaceGitStashClient ||
          !(connection as MobileWorkspaceGitStashClient)
              .supportsWorkspaceGitStash) {
        throw StateError('Stash catalog unavailable.');
      }
      final state = await (connection as MobileWorkspaceGitStashClient)
          .loadWorkspaceGitStashes(widget.workspaceId);
      if (!_current(connection) || state.workspaceId != widget.workspaceId) {
        throw StateError('Stash scope changed.');
      }
      setState(() {
        _state = state;
        _connection = connection;
      });
    } on Object {
      if (mounted) {
        setState(
          () => _notice = 'Could not verify stash list. Refresh to retry.',
        );
      }
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  Future<void> _preview(MobileGitStashItem item) async {
    final connection = _connection;
    if (_busy ||
        connection == null ||
        !_current(connection) ||
        connection is! MobileWorkspaceGitStashPreviewClient ||
        !(connection as MobileWorkspaceGitStashPreviewClient)
            .supportsWorkspaceGitStashPreview) {
      return;
    }
    setState(() => _opening = true);
    FocusManager.instance.primaryFocus?.unfocus();
    try {
      await Navigator.of(context).push<void>(
        MaterialPageRoute(
          builder: (_) => WorkspaceGitStashPreviewScreen(
            workspaceId: widget.workspaceId,
            item: item,
            load: () async {
              if (!_current(connection)) throw StateError('Host changed.');
              final preview =
                  await (connection as MobileWorkspaceGitStashPreviewClient)
                      .previewWorkspaceGitStash(widget.workspaceId, item.oid);
              if (!_current(connection)) throw StateError('Host changed.');
              return preview;
            },
          ),
        ),
      );
    } finally {
      if (mounted) setState(() => _opening = false);
    }
  }

  Future<void> _copy(MobileGitStashItem item) async {
    final connection = _connection;
    if (connection == null || !_current(connection)) return;
    try {
      await Clipboard.setData(ClipboardData(text: item.oid));
      if (mounted) setState(() => _notice = 'Stash ID copied');
    } on Object {
      if (mounted) setState(() => _notice = 'Could not copy stash ID');
    }
  }

  Future<void> _dropSelected() async {
    final observed = _state;
    final connection = _connection;
    if (_busy ||
        observed == null ||
        connection == null ||
        !_current(connection) ||
        !canReviewMobileStashBatch(observed) ||
        connection is! MobileWorkspaceGitStashClient ||
        connection is! MobileWorkspaceGitStashManageClient ||
        !(connection as MobileWorkspaceGitStashManageClient)
            .supportsWorkspaceGitStashManage) {
      return;
    }
    final selected = observed.items
        .where((item) => _selected.contains(item.oid))
        .toList(growable: false);
    if (selected.isEmpty ||
        selected.length != _selected.length ||
        selected.length > mobileStashSelectionLimit) {
      return;
    }
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() => _confirming = true);
    try {
      final approved = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: const MobileText('Drop selected stashes?'),
          scrollable: true,
          content: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                mobileText(
                  context,
                  'Permanently remove {count} selected stashes from the repository shared by all worktrees? Working files and the index will not be changed.',
                  {'count': selected.length},
                ),
              ),
              const SizedBox(height: 8),
              for (final item in selected)
                Padding(
                  padding: const EdgeInsets.symmetric(vertical: 4),
                  child: Text('${item.oid.substring(0, 12)} · ${item.message}'),
                ),
              const SizedBox(height: 8),
              const MobileText(
                'The batch stops if the stash list or branch changes, or a reply is unconfirmed.',
              ),
            ],
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: MobileText(
                'Drop {count} stashes',
                values: {'count': selected.length},
              ),
            ),
          ],
        ),
      );
      if (!mounted ||
          approved != true ||
          !_current(connection) ||
          ModalRoute.of(context)?.isCurrent != true) {
        return;
      }
      setState(() {
        _confirming = false;
        _mutating = true;
        _notice = null;
        _requested = selected.length;
        _confirmed = 0;
      });
      final receipt = await dropReviewedMobileStashes(
        observed: observed,
        selected: selected,
        client: connection as MobileWorkspaceGitStashClient,
        manager: connection as MobileWorkspaceGitStashManageClient,
        stillCurrent: () => _current(connection),
        onProgress: (count) {
          if (mounted) setState(() => _confirmed = count);
        },
      );
      if (!mounted) return;
      setState(() {
        _selected.clear();
        _state = receipt.state;
        if (!receipt.complete) _connection = null;
        _notice = receipt.complete
            ? 'Dropped ${receipt.confirmed} stashes.'
            : 'Confirmed ${receipt.confirmed} of ${receipt.requested}. ${receipt.uncertain ? 'Last removal unconfirmed.' : 'Repository or connection changed.'} Refresh and review before retrying.';
      });
    } finally {
      if (mounted) {
        setState(() {
          _confirming = false;
          _mutating = false;
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final connection = ref
        .watch(workspaceClientProvider(widget.hostId))
        .asData
        ?.value;
    final state = identical(connection, _connection) && connection != null
        ? _state
        : null;
    final query = _query.text.trim().toLowerCase();
    final items = state?.items ?? const <MobileGitStashItem>[];
    final visible = items
        .where(
          (item) =>
              item.message.toLowerCase().contains(query) ||
              item.oid.toLowerCase().contains(query),
        )
        .toList();
    final supportsPreview =
        connection is MobileWorkspaceGitStashPreviewClient &&
        (connection as MobileWorkspaceGitStashPreviewClient)
            .supportsWorkspaceGitStashPreview;
    final canSelect =
        state != null &&
        canReviewMobileStashBatch(state) &&
        connection is MobileWorkspaceGitStashManageClient &&
        (connection as MobileWorkspaceGitStashManageClient)
            .supportsWorkspaceGitStashManage;
    final hidden = _selected
        .where((oid) => !visible.any((item) => item.oid == oid))
        .length;
    return PopScope(
      canPop: !_mutating,
      child: Scaffold(
        appBar: AppBar(
          title: const MobileText('Manage stashes'),
          actions: [
            IconButton(
              tooltip: mobileText(context, 'Refresh stash selection'),
              onPressed: _busy ? null : _reload,
              icon: const Icon(Icons.refresh),
            ),
          ],
        ),
        body: SafeArea(
          child: LayoutBuilder(
            builder: (context, constraints) {
              final footer = Padding(
                padding: const EdgeInsets.fromLTRB(12, 4, 12, 8),
                child: FilledButton.icon(
                  onPressed: !_busy && canSelect && _selected.isNotEmpty
                      ? _dropSelected
                      : null,
                  icon: const Icon(Icons.delete_outline),
                  label: MobileText(
                    'Review drop ({count})',
                    values: {'count': _selected.length},
                  ),
                ),
              );
              final compact = constraints.maxHeight < 260;
              return Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Expanded(
                    child: CustomScrollView(
                      keyboardDismissBehavior:
                          ScrollViewKeyboardDismissBehavior.onDrag,
                      slivers: [
                        SliverToBoxAdapter(
                          child: Padding(
                            padding: const EdgeInsets.all(12),
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.stretch,
                              children: [
                                const MobileText(
                                  'Shared repository stashes · all worktrees',
                                ),
                                if (state?.branch != null)
                                  MobileText(
                                    'Current branch: {branch}',
                                    values: {'branch': state!.branch},
                                  ),
                                TextField(
                                  controller: _query,
                                  readOnly: _busy,
                                  textInputAction: TextInputAction.search,
                                  onChanged: (_) => setState(() {}),
                                  onSubmitted: (_) => FocusManager
                                      .instance
                                      .primaryFocus
                                      ?.unfocus(),
                                  decoration: InputDecoration(
                                    hintText: mobileText(
                                      context,
                                      'Find stash message or ID',
                                    ),
                                    prefixIcon: const Icon(Icons.search),
                                    suffixIcon: _query.text.isEmpty
                                        ? null
                                        : IconButton(
                                            tooltip: mobileText(
                                              context,
                                              'Clear stash filter',
                                            ),
                                            onPressed: _busy
                                                ? null
                                                : () => setState(_query.clear),
                                            icon: const Icon(Icons.close),
                                          ),
                                  ),
                                ),
                                Wrap(
                                  spacing: 4,
                                  crossAxisAlignment: WrapCrossAlignment.center,
                                  children: [
                                    Text(
                                      mobileText(
                                        context,
                                        '{visible} of {total} stashes · {selected} selected',
                                        {
                                          'visible': visible.length,
                                          'total': items.length,
                                          'selected': _selected.length,
                                        },
                                      ),
                                    ),
                                    if (canSelect)
                                      TextButton(
                                        onPressed:
                                            _busy ||
                                                visible.isEmpty ||
                                                _selected.length >=
                                                    mobileStashSelectionLimit
                                            ? null
                                            : () => setState(() {
                                                for (final item in visible) {
                                                  if (_selected.length >=
                                                      mobileStashSelectionLimit) {
                                                    break;
                                                  }
                                                  _selected.add(item.oid);
                                                }
                                              }),
                                        child: const MobileText(
                                          'Select visible',
                                        ),
                                      ),
                                    if (_selected.isNotEmpty)
                                      TextButton(
                                        onPressed: _busy
                                            ? null
                                            : () => setState(_selected.clear),
                                        child: const MobileText(
                                          'Clear selection',
                                        ),
                                      ),
                                  ],
                                ),
                                if (hidden > 0)
                                  MobileText(
                                    '{count} selected outside filter',
                                    values: {'count': hidden},
                                  ),
                                if (_selected.length >=
                                    mobileStashSelectionLimit)
                                  const MobileText('Maximum 50 selected'),
                                if (state?.truncated == true)
                                  const MobileText(
                                    'Showing the first 100 stashes. Batch drop requires a complete list.',
                                  ),
                                if (state != null &&
                                    !state.truncated &&
                                    !canSelect)
                                  const MobileText(
                                    'Batch drop unavailable for this catalog or Host. Individual operations remain on the Stash page.',
                                  ),
                                if (_state != null && state == null)
                                  const MobileText(
                                    'Host connection changed. Refresh before continuing.',
                                  ),
                                if (_notice != null) Text(_notice!),
                                if (_mutating) ...[
                                  LinearProgressIndicator(
                                    value: _requested == 0
                                        ? null
                                        : _confirmed / _requested,
                                  ),
                                  MobileText(
                                    '{confirmed} / {total} confirmed',
                                    values: {
                                      'confirmed': _confirmed,
                                      'total': _requested,
                                    },
                                  ),
                                ] else if (_loading)
                                  const LinearProgressIndicator(minHeight: 2),
                              ],
                            ),
                          ),
                        ),
                        if (visible.isEmpty)
                          SliverToBoxAdapter(
                            child: Padding(
                              padding: const EdgeInsets.all(16),
                              child: Center(
                                child: MobileText(
                                  _loading
                                      ? 'Loading stashes…'
                                      : state == null
                                      ? 'Refresh the stash list'
                                      : 'No matching stashes',
                                ),
                              ),
                            ),
                          )
                        else
                          SliverList.builder(
                            itemCount: visible.length,
                            itemBuilder: (context, index) {
                              final item = visible[index];
                              final checked = _selected.contains(item.oid);
                              return ListTile(
                                key: ValueKey((
                                  'stash-manage',
                                  item.oid,
                                  index,
                                )),
                                leading: canSelect
                                    ? Checkbox(
                                        value: checked,
                                        onChanged:
                                            _busy ||
                                                (!checked &&
                                                    _selected.length >=
                                                        mobileStashSelectionLimit)
                                            ? null
                                            : (value) => setState(() {
                                                if (value == true) {
                                                  _selected.add(item.oid);
                                                } else {
                                                  _selected.remove(item.oid);
                                                }
                                              }),
                                      )
                                    : const Icon(Icons.inventory_2_outlined),
                                title: Text(
                                  item.message,
                                  maxLines: 3,
                                  overflow: TextOverflow.ellipsis,
                                ),
                                subtitle: Text(item.oid.substring(0, 12)),
                                onTap: supportsPreview && !_busy
                                    ? () => _preview(item)
                                    : null,
                                trailing: PopupMenuButton<String>(
                                  tooltip: mobileText(
                                    context,
                                    'Stash details actions',
                                  ),
                                  enabled: !_busy,
                                  onSelected: (value) {
                                    if (value == 'preview') {
                                      unawaited(_preview(item));
                                    }
                                    if (value == 'copy') unawaited(_copy(item));
                                  },
                                  itemBuilder: (_) => [
                                    if (supportsPreview)
                                      const PopupMenuItem(
                                        value: 'preview',
                                        child: MobileText('Preview stash diff'),
                                      ),
                                    const PopupMenuItem(
                                      value: 'copy',
                                      child: MobileText('Copy stash ID'),
                                    ),
                                  ],
                                ),
                              );
                            },
                          ),
                        if (compact && canSelect)
                          SliverToBoxAdapter(child: footer),
                      ],
                    ),
                  ),
                  if (!compact && canSelect) footer,
                ],
              );
            },
          ),
        ),
      ),
    );
  }
}
