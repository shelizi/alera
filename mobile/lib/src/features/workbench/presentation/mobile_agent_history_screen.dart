import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';

import 'dart:async';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_dropdown_field.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_history.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_history_recovery_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

typedef _HistoryAccount = ({String provider, String account});

_HistoryAccount _accountOf(MobileHistorySource source) =>
    (provider: source.provider, account: source.accountId);

String _accountName(_HistoryAccount account) =>
    '${account.provider} · Account ${account.account.substring(0, 8)}…${account.account.substring(60)}';

class const MobileAgentHistoryScreen({super.key, required final String hostId})
    extends ConsumerStatefulWidget {
  @override
  ConsumerState<MobileAgentHistoryScreen> createState() =>
      _MobileAgentHistoryScreenState();
}

class _MobileAgentHistoryScreenState
    extends ConsumerState<MobileAgentHistoryScreen> {
  static final _logger = Logger('MobileAgentHistoryScreen');
  final _query = TextEditingController();
  String? _workspaceId;
  String _provider = '';
  _HistoryAccount? _account;
  MobileHistorySearchResult? _result;
  MobileWorkspaceClient? _resultClient;
  bool _busy = false;
  String? _error;
  int _generation = 0;

  @override
  void didUpdateWidget(covariant MobileAgentHistoryScreen oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.hostId != widget.hostId) {
      _workspaceId = null;
      _provider = '';
      _query.clear();
      _invalidate();
    }
  }

  @override
  void dispose() {
    _generation++;
    _query.dispose();
    super.dispose();
  }

  void _invalidate() {
    _generation++;
    _result = null;
    _resultClient = null;
    _account = null;
    _error = null;
    _busy = false;
  }

  bool _sameConnection(String host, MobileWorkspaceClient client) =>
      mounted &&
      widget.hostId == host &&
      identical(ref.read(workspaceClientProvider(host)).asData?.value, client);

  Future<void> _search() async {
    final host = widget.hostId;
    final workspace = _workspaceId;
    final query = _query.text.trim();
    final provider = _provider;
    if (_busy || query.isEmpty || query.runes.length > 256) return;
    FocusManager.instance.primaryFocus?.unfocus();
    final generation = ++_generation;
    setState(() {
      _busy = true;
      _result = null;
      _resultClient = null;
      _account = null;
      _error = null;
    });
    try {
      final client = await ref.read(workspaceClientProvider(host).future);
      if (!mounted ||
          generation != _generation ||
          !_sameConnection(host, client)) {
        return;
      }
      if (client is! MobileAgentHistoryClient ||
          !(client as MobileAgentHistoryClient).supportsAgentHistory) {
        throw UnsupportedError(
          'Update the paired Host for historical sessions.',
        );
      }
      final result = await (client as MobileAgentHistoryClient)
          .searchAgentHistory(
            workspaceId: workspace,
            text: query,
            provider: provider.isEmpty ? null : provider,
          );
      if (!mounted ||
          generation != _generation ||
          !_sameConnection(host, client)) {
        return;
      }
      if (result.workspaceId != workspace ||
          result.items.length > 100 ||
          result.items.any(
            (item) =>
                !item.source.valid ||
                (workspace != null && item.source.workspaceId != workspace) ||
                (provider.isNotEmpty && item.source.provider != provider),
          )) {
        throw StateError('History result scope changed.');
      }
      setState(() {
        _result = result;
        _resultClient = client;
      });
    } on Object catch (error, trace) {
      _logger.warning(
        'History search failed (${error.runtimeType})',
        null,
        trace,
      );
      if (mounted && generation == _generation) {
        setState(() {
          _result = null;
          _resultClient = null;
          _error =
              'Could not search the connected Host. Reconnect or try again.';
        });
      }
    } finally {
      if (mounted && generation == _generation) setState(() => _busy = false);
    }
  }

  Future<void> _open(MobileHistoryHit hit, {bool recover = false}) async {
    final client = _resultClient;
    final result = _result;
    if (client == null ||
        result == null ||
        !_sameConnection(widget.hostId, client) ||
        !result.items.contains(hit) ||
        (_account != null && _accountOf(hit.source) != _account) ||
        (_workspaceId != null && hit.source.workspaceId != _workspaceId)) {
      return;
    }
    FocusManager.instance.primaryFocus?.unfocus();
    await Navigator.of(context).push(
      MaterialPageRoute<void>(
        builder: (_) => recover
            ? MobileAgentHistoryRecoveryScreen(
                hostId: widget.hostId,
                source: hit.source,
              )
            : _MobileHistoryPreviewScreen(hostId: widget.hostId, hit: hit),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final workspaces = ref
        .watch(workspaceListControllerProvider(widget.hostId))
        .value;
    final client = ref
        .watch(workspaceClientProvider(widget.hostId))
        .asData
        ?.value;
    final result = client != null && identical(client, _resultClient)
        ? _result
        : null;
    final recovery =
        client is MobileAgentHistoryRecoveryClient &&
        (client as MobileAgentHistoryRecoveryClient)
            .supportsAgentHistoryRecovery;
    final projects = {
      for (final project in workspaces?.projects ?? [])
        project.id: project.name,
    };
    final catalog = workspaces?.workspaces ?? [];
    final names = {
      for (final workspace in catalog)
        workspace.id:
            '${projects[workspace.projectId] ?? workspace.projectId} / ${workspace.name}',
    };
    final accounts = {
      for (final hit in result?.items ?? const <MobileHistoryHit>[])
        _accountOf(hit.source),
    }.toList()..sort((a, b) => _accountName(a).compareTo(_accountName(b)));
    final visible =
        result?.items
            .where(
              (hit) => _account == null || _accountOf(hit.source) == _account,
            )
            .toList() ??
        const <MobileHistoryHit>[];
    final canSearch =
        !_busy &&
        _query.text.trim().isNotEmpty &&
        _query.text.trim().runes.length <= 256;
    return Scaffold(
      appBar: AppBar(
        title: const MobileText('Agent History'),
        actions: [
          IconButton(
            tooltip: mobileText(context, 'Refresh history search'),
            onPressed: canSearch ? _search : null,
            icon: const Icon(Icons.refresh),
          ),
        ],
      ),
      body: SafeArea(
        child: CustomScrollView(
          keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
          slivers: [
            SliverToBoxAdapter(
              child: Padding(
                padding: AleraTokens.contentPadding,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    TextField(
                      controller: _query,
                      textInputAction: TextInputAction.search,
                      onSubmitted: (_) => _search(),
                      onChanged: (_) => setState(_invalidate),
                      decoration: InputDecoration(
                        hintText: mobileText(
                          context,
                          'Search indexed session previews',
                        ),
                        prefixIcon: const Icon(Icons.search),
                        suffixIcon: _query.text.isEmpty
                            ? null
                            : IconButton(
                                tooltip: mobileText(
                                  context,
                                  'Clear history query',
                                ),
                                icon: const Icon(Icons.clear),
                                onPressed: () => setState(() {
                                  _query.clear();
                                  _invalidate();
                                }),
                              ),
                      ),
                    ),
                    const SizedBox(height: 8),
                    FilledButton(
                      onPressed: canSearch ? _search : null,
                      child: const MobileText('Search history'),
                    ),
                    const SizedBox(height: 8),
                    AleraDropdownField<String>(
                      value: _workspaceId ?? '',
                      labelText: mobileText(context, 'Workspace'),
                      hintText: mobileText(context, 'All workspaces'),
                      filterable: true,
                      entries: [
                        AleraDropdownFieldEntry(
                          value: '',
                          label: mobileText(context, 'All workspaces'),
                        ),
                        for (final workspace in catalog)
                          AleraDropdownFieldEntry(
                            value: workspace.id,
                            label: names[workspace.id]!,
                          ),
                        if (_workspaceId != null &&
                            !names.containsKey(_workspaceId))
                          AleraDropdownFieldEntry(
                            value: _workspaceId!,
                            label: mobileText(context, 'Previous workspace'),
                            enabled: false,
                          ),
                      ],
                      onChanged: (value) => setState(() {
                        _workspaceId = value.isEmpty ? null : value;
                        _invalidate();
                      }),
                    ),
                    const SizedBox(height: 8),
                    AleraDropdownField<String>(
                      value: _provider,
                      labelText: mobileText(context, 'Provider'),
                      entries: [
                        AleraDropdownFieldEntry(
                          value: '',
                          label: mobileText(context, 'All providers'),
                        ),
                        AleraDropdownFieldEntry(value: 'codex', label: 'Codex'),
                        AleraDropdownFieldEntry(
                          value: 'claude',
                          label: 'Claude',
                        ),
                      ],
                      onChanged: (value) => setState(() {
                        _provider = value;
                        _invalidate();
                      }),
                    ),
                    if (accounts.length > 1) ...[
                      const SizedBox(height: 8),
                      AleraDropdownField<_HistoryAccount?>(
                        value: _account,
                        labelText: mobileText(
                          context,
                          'Source account (returned matches)',
                        ),
                        entries: [
                          AleraDropdownFieldEntry(
                            value: null,
                            label: mobileText(context, 'All source accounts'),
                          ),
                          for (final account in accounts)
                            AleraDropdownFieldEntry(
                              value: account,
                              label: _accountName(account),
                            ),
                        ],
                        filterable: true,
                        onChanged: (value) => setState(() => _account = value),
                      ),
                    ],
                    if (_busy) const LinearProgressIndicator(),
                    if (_error != null) MobileText(_error!),
                    if (_result != null && result == null)
                      const MobileText(
                        'Host connection changed. Search again.',
                      ),
                    if (result != null)
                      Padding(
                        padding: const EdgeInsets.only(top: 8),
                        child: Text(
                          mobileText(context, '{visible} of {total} matches', {
                                'visible': visible.length,
                                'total': result.items.length,
                              }) +
                              (result.scanTruncated
                                  ? ' · ${mobileText(context, 'bounded scan; more sessions may exist')}'
                                  : ''),
                        ),
                      ),
                  ],
                ),
              ),
            ),
            if (result == null || visible.isEmpty)
              SliverFillRemaining(
                hasScrollBody: false,
                child: Center(
                  child: Padding(
                    padding: AleraTokens.contentPadding,
                    child: MobileText(
                      result == null
                          ? 'Search across all registered workspaces, or narrow by workspace and provider.'
                          : 'No matching sessions',
                      textAlign: TextAlign.center,
                    ),
                  ),
                ),
              )
            else
              SliverList.builder(
                itemCount: visible.length,
                itemBuilder: (context, index) {
                  final hit = visible[index];
                  return ListTile(
                    title: Text(
                      hit.title,
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                    ),
                    subtitle: Text(
                      [
                        names[hit.source.workspaceId] ?? hit.source.workspaceId,
                        hit.source.provider,
                        hit.source.accountLabel,
                        if (hit.matchField != null)
                          mobileText(context, 'Matched: {field}', {
                            'field': mobileText(
                              context,
                              switch (hit.matchField) {
                                'title' => 'Title',
                                'goal' => 'Goal',
                                'progress' => 'Progress',
                                'milestone' => 'Milestone',
                                _ => 'History',
                              },
                            ),
                          }),
                        hit.goal,
                      ].where((part) => part.isNotEmpty).join(' · '),
                      maxLines: 4,
                      overflow: TextOverflow.ellipsis,
                    ),
                    trailing: recovery
                        ? IconButton(
                            tooltip: mobileText(
                              context,
                              'Locate or recover {title}',
                              {'title': hit.title},
                            ),
                            icon: const Icon(Icons.restore),
                            onPressed: () => _open(hit, recover: true),
                          )
                        : const Icon(Icons.chevron_right),
                    onTap: () => _open(hit),
                  );
                },
              ),
          ],
        ),
      ),
    );
  }
}

class const _MobileHistoryPreviewScreen({
  required final String hostId,
  required final MobileHistoryHit hit,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<_MobileHistoryPreviewScreen> createState() =>
      _MobileHistoryPreviewScreenState();
}

enum _HistoryRole { all, user, assistant }

class _MobileHistoryPreviewScreenState
    extends ConsumerState<_MobileHistoryPreviewScreen> {
  static final _logger = Logger('MobileHistoryPreview');
  final List<MobileHistoryMessage> _messages = [];
  final _find = TextEditingController();
  int? _nextBefore;
  bool _loading = true;
  String? _error;
  bool _finding = false;
  _HistoryRole _role = _HistoryRole.all;
  MobileHistoryMessage? _selected;
  MobileWorkspaceClient? _sourceClient;
  static const _maxRetainedMessages = 300;

  @override
  void initState() {
    super.initState();
    unawaited(_load(null));
  }

  @override
  void dispose() {
    _find.dispose();
    super.dispose();
  }

  List<MobileHistoryMessage> get _matches {
    final query = _find.text.trim().toLowerCase();
    return _messages
        .where(
          (message) =>
              (_role == _HistoryRole.all || message.role == _role.name) &&
              message.text.toLowerCase().contains(query),
        )
        .toList();
  }

  bool _sameConnection(MobileWorkspaceClient client) =>
      mounted &&
      identical(
        ref.read(workspaceClientProvider(widget.hostId)).asData?.value,
        client,
      );

  Future<void> _load(int? before) async {
    setState(() {
      _loading = true;
      _error = null;
      if (before == null) {
        _messages.clear();
        _selected = null;
        _nextBefore = null;
        _sourceClient = null;
      }
    });
    try {
      final client = await ref.read(
        workspaceClientProvider(widget.hostId).future,
      );
      if (!_sameConnection(client) ||
          (before != null && !identical(_sourceClient, client))) {
        throw StateError('Host connection changed.');
      }
      if (client is! MobileAgentHistoryClient ||
          !(client as MobileAgentHistoryClient).supportsAgentHistory) {
        throw UnsupportedError('Host history unavailable.');
      }
      final page = await (client as MobileAgentHistoryClient)
          .previewAgentHistory(widget.hit.source, before: before);
      if (!mounted) return;
      if (!_sameConnection(client) ||
          !widget.hit.source.matches(page.source) ||
          page.messages.length > 60 ||
          page.messages.any(
            (message) => !const {'user', 'assistant'}.contains(message.role),
          ) ||
          (page.nextBefore != null &&
              (page.nextBefore! <= 0 ||
                  (before != null && page.nextBefore! >= before)))) {
        throw StateError('Historical message identity or cursor changed.');
      }
      setState(() {
        _sourceClient = client;
        final remaining = _maxRetainedMessages - _messages.length;
        final added = page.messages.length > remaining
            ? page.messages.skip(page.messages.length - remaining).toList()
            : page.messages;
        _messages.insertAll(0, added);
        _nextBefore =
            page.nextBefore ??
            (added.length < page.messages.length ? before ?? 1 : null);
        if (_finding && !_matches.contains(_selected)) {
          _selected = _matches.lastOrNull;
        }
      });
    } on Object catch (error, trace) {
      _logger.warning(
        'History preview failed (${error.runtimeType})',
        null,
        trace,
      );
      if (mounted) {
        setState(() {
          _messages.clear();
          _nextBefore = null;
          _sourceClient = null;
          _selected = null;
          _error =
              'Could not verify the selected native session or authorization.';
        });
      }
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  void _resetMatch() => _selected = _matches.lastOrNull;

  Future<void> _copy(MobileHistoryMessage message) async {
    final client = _sourceClient;
    if (client == null ||
        !_sameConnection(client) ||
        !_messages.contains(message)) {
      return;
    }
    try {
      await Clipboard.setData(ClipboardData(text: message.text));
      if (mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(const SnackBar(content: MobileText('Message copied')));
      }
    } on Object {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(content: MobileText('Could not copy message')),
        );
      }
    }
  }

  Widget _messageCard(MobileHistoryMessage message) => Card(
    child: Padding(
      padding: AleraTokens.contentPadding,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              Expanded(
                child: Text(
                  mobileText(
                    context,
                    message.role == 'user' ? 'You' : 'Assistant',
                  ),
                  style: Theme.of(context).textTheme.titleSmall,
                ),
              ),
              IconButton(
                tooltip: mobileText(context, 'Copy message'),
                icon: const Icon(Icons.copy),
                onPressed: () => _copy(message),
              ),
            ],
          ),
          if (message.timestamp != null)
            Text(
              message.timestamp!,
              style: Theme.of(context).textTheme.bodySmall,
            ),
          const SizedBox(height: AleraTokens.space4),
          SelectableText(message.text),
        ],
      ),
    ),
  );

  @override
  Widget build(BuildContext context) {
    final client = ref
        .watch(workspaceClientProvider(widget.hostId))
        .asData
        ?.value;
    final connected = client != null && identical(client, _sourceClient);
    final supportsRecovery =
        connected &&
        !_loading &&
        client is MobileAgentHistoryRecoveryClient &&
        (client as MobileAgentHistoryRecoveryClient)
            .supportsAgentHistoryRecovery;
    final matches = connected && _finding
        ? _matches
        : const <MobileHistoryMessage>[];
    final selected = _selected;
    final selectedIndex = selected == null ? -1 : matches.indexOf(selected);
    final display = connected
        ? (_finding
              ? (selectedIndex < 0
                    ? const <MobileHistoryMessage>[]
                    : [matches[selectedIndex]])
              : _messages)
        : const <MobileHistoryMessage>[];
    return Scaffold(
      appBar: AppBar(
        title: const MobileText('Historical messages'),
        actions: [
          IconButton(
            tooltip: mobileText(
              context,
              _finding ? 'Close message search' : 'Find in messages',
            ),
            icon: Icon(_finding ? Icons.close : Icons.search),
            onPressed: !connected || _loading
                ? null
                : () => setState(() {
                    _finding = !_finding;
                    _find.clear();
                    _role = _HistoryRole.all;
                    _resetMatch();
                  }),
          ),
          IconButton(
            tooltip: mobileText(context, 'Reload messages'),
            icon: const Icon(Icons.refresh),
            onPressed: _loading ? null : () => _load(null),
          ),
          if (supportsRecovery)
            IconButton(
              tooltip: mobileText(context, 'Locate or recover session'),
              icon: const Icon(Icons.restore),
              onPressed: () => Navigator.of(context).push(
                MaterialPageRoute<void>(
                  builder: (_) => MobileAgentHistoryRecoveryScreen(
                    hostId: widget.hostId,
                    source: widget.hit.source,
                  ),
                ),
              ),
            ),
        ],
      ),
      body: SafeArea(
        child: CustomScrollView(
          keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
          slivers: [
            SliverToBoxAdapter(
              child: Padding(
                padding: AleraTokens.contentPadding,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Text(
                      widget.hit.title,
                      style: Theme.of(context).textTheme.titleMedium,
                    ),
                    Text(
                      '${widget.hit.source.provider} · ${widget.hit.source.accountLabel} · ${mobileText(context, 'Read only')}',
                    ),
                    if (_loading) const LinearProgressIndicator(),
                    if (_error != null) MobileText(_error!),
                    if (!connected && !_loading && _error == null)
                      const MobileText(
                        'Host connection changed. Reload messages.',
                      ),
                    if (connected) ...[
                      if (_finding) ...[
                        TextField(
                          controller: _find,
                          textInputAction: TextInputAction.search,
                          onSubmitted: (_) =>
                              FocusManager.instance.primaryFocus?.unfocus(),
                          onChanged: (_) => setState(_resetMatch),
                          decoration: InputDecoration(
                            hintText: mobileText(
                              context,
                              'Search loaded messages',
                            ),
                            prefixIcon: Icon(Icons.search),
                          ),
                        ),
                        Wrap(
                          spacing: 8,
                          children: [
                            for (final role in _HistoryRole.values)
                              ChoiceChip(
                                label: MobileText(switch (role) {
                                  _HistoryRole.all => 'All',
                                  _HistoryRole.user => 'You',
                                  _HistoryRole.assistant => 'Assistant',
                                }),
                                selected: _role == role,
                                onSelected: (_) => setState(() {
                                  _role = role;
                                  _resetMatch();
                                }),
                              ),
                          ],
                        ),
                        Row(
                          children: [
                            IconButton(
                              tooltip: mobileText(
                                context,
                                'Previous message match',
                              ),
                              icon: const Icon(Icons.chevron_left),
                              onPressed: selectedIndex > 0
                                  ? () => setState(
                                      () => _selected =
                                          matches[selectedIndex - 1],
                                    )
                                  : null,
                            ),
                            Expanded(
                              child: Text(
                                selectedIndex < 0
                                    ? mobileText(context, 'No loaded matches')
                                    : mobileText(
                                        context,
                                        'Match {index} / {total}',
                                        {
                                          'index': selectedIndex + 1,
                                          'total': matches.length,
                                        },
                                      ),
                                textAlign: TextAlign.center,
                              ),
                            ),
                            IconButton(
                              tooltip: mobileText(
                                context,
                                'Next message match',
                              ),
                              icon: const Icon(Icons.chevron_right),
                              onPressed:
                                  selectedIndex >= 0 &&
                                      selectedIndex < matches.length - 1
                                  ? () => setState(
                                      () => _selected =
                                          matches[selectedIndex + 1],
                                    )
                                  : null,
                            ),
                          ],
                        ),
                        Text(
                          mobileText(
                            context,
                            'Search covers {count} loaded messages only.',
                            {'count': _messages.length},
                          ),
                          style: Theme.of(context).textTheme.bodySmall,
                        ),
                      ],
                      if (_nextBefore != null &&
                          _messages.length < _maxRetainedMessages)
                        TextButton(
                          onPressed: _loading ? null : () => _load(_nextBefore),
                          child: const MobileText('Load older messages'),
                        ),
                      if (_nextBefore != null &&
                          _messages.length >= _maxRetainedMessages)
                        const MobileText(
                          'Reached the mobile preview limit of 300 messages.',
                        ),
                    ],
                  ],
                ),
              ),
            ),
            SliverList.builder(
              itemCount: display.length,
              itemBuilder: (context, index) => _messageCard(display[index]),
            ),
          ],
        ),
      ),
    );
  }
}
