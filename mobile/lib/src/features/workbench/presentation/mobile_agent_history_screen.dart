import 'dart:async';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_dropdown_field.dart';
import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_history.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_history_recovery_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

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
  MobileHistoryAccess? _access;
  MobileHistorySearchResult? _result;
  bool _busy = false;
  String? _error;
  int _generation = 0;
  Timer? _expiry;

  @override
  void dispose() {
    _expiry?.cancel();
    _query.dispose();
    super.dispose();
  }

  Future<MobileAgentHistoryClient> _client() async {
    final client = await ref.read(
      workspaceClientProvider(widget.hostId).future,
    );
    if (client is! MobileAgentHistoryClient ||
        !(client as MobileAgentHistoryClient).supportsAgentHistory) {
      throw UnsupportedError('Update the paired Host for historical sessions.');
    }
    return client as MobileAgentHistoryClient;
  }

  void _setAccess(MobileHistoryAccess access) {
    _expiry?.cancel();
    _access = access;
    if (!access.usable) {
      _result = null;
      return;
    }
    _expiry = Timer(access.expiresAt!.difference(DateTime.now()), () {
      if (!mounted) return;
      setState(() {
        _generation++;
        _access = null;
        _result = null;
        _busy = false;
        _error = 'History authorization expired. Renew it on the Host.';
      });
    });
  }

  Future<void> _selectWorkspace(String id) async {
    final generation = ++_generation;
    setState(() {
      _expiry?.cancel();
      _workspaceId = id;
      _access = null;
      _result = null;
      _error = null;
      _busy = true;
    });
    try {
      final access = await (await _client()).loadHistoryAccess(id);
      if (mounted && generation == _generation) {
        setState(() => _setAccess(access));
      }
    } on Object catch (error, trace) {
      _logger.warning(
        'History authorization lookup failed (${error.runtimeType})',
        null,
        trace,
      );
      if (mounted && generation == _generation) {
        setState(
          () => _error = 'History access unavailable. Use a directly paired phone over LAN or VPN.',
        );
      }
    } finally {
      if (mounted && generation == _generation) setState(() => _busy = false);
    }
  }

  Future<void> _search() async {
    final workspace = _workspaceId;
    final query = _query.text.trim();
    final provider = _provider;
    if (_busy ||
        workspace == null ||
        _access?.usable != true ||
        query.isEmpty ||
        query.runes.length > 256) {
      return;
    }
    final approved = await showDialog<bool>(
      context: context,
      builder: (_) => const AleraConfirmDialog(
        title: 'Search historical sessions',
        message: 'Allow the Host to index bounded user-message previews for this workspace and return matching session previews to this phone?',
        confirmLabel: 'Search',
      ),
    );
    if (!mounted ||
        approved != true ||
        _workspaceId != workspace ||
        _provider != provider ||
        _query.text.trim() != query ||
        _access?.usable != true) {
      return;
    }
    final generation = ++_generation;
    setState(() {
      _busy = true;
      _result = null;
      _error = null;
    });
    try {
      final client = await _client();
      final result = await client.searchAgentHistory(
        workspaceId: workspace,
        text: query,
        provider: provider.isEmpty ? null : provider,
      );
      if (!mounted || generation != _generation || _access?.usable != true) {
        return;
      }
      setState(() => _result = result);
    } on Object catch (error, trace) {
      _logger.warning(
        'History search failed (${error.runtimeType})',
        null,
        trace,
      );
      if (mounted && generation == _generation) {
        setState(() {
          _access = null;
          _result = null;
          _error = 'Search not confirmed. Refresh authorization and try again.';
        });
      }
    } finally {
      if (mounted && generation == _generation) setState(() => _busy = false);
    }
  }

  Future<void> _open(MobileHistoryHit hit) async {
    if (_access?.usable != true || hit.source.workspaceId != _workspaceId) {
      return;
    }
    final expiresAt = _access!.expiresAt!;
    final approved = await showDialog<bool>(
      context: context,
      builder: (_) => const AleraConfirmDialog(
        title: 'Preview historical messages',
        message: 'Read only the verified user and assistant messages of this native session? No terminal will be started.',
        confirmLabel: 'Preview',
      ),
    );
    if (!mounted ||
        approved != true ||
        _access?.usable != true ||
        hit.source.workspaceId != _workspaceId) {
      return;
    }
    await Navigator.of(context).push(
      MaterialPageRoute<void>(
        builder: (_) => _MobileHistoryPreviewScreen(
          hostId: widget.hostId,
          hit: hit,
          expiresAt: expiresAt,
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final workspaces = ref
        .watch(workspaceListControllerProvider(widget.hostId))
        .value;
    final projects = {
      for (final project in workspaces?.projects ?? [])
        project.id: project.name,
    };
    final active = (workspaces?.workspaces ?? [])
        .where(
          (workspace) => workspace.status == 'active' && !workspace.isArchived,
        )
        .toList();
    final access = _access;
    final result = _result;
    return Scaffold(
      appBar: AppBar(
        title: const Text('Agent History'),
        actions: [
          IconButton(
            tooltip: 'Refresh history access',
            onPressed: _workspaceId == null || _busy
                ? null
                : () => _selectWorkspace(_workspaceId!),
            icon: const Icon(Icons.refresh),
          ),
        ],
      ),
      body: SafeArea(
        child: Column(
          children: [
            Padding(
              padding: AleraTokens.contentPadding,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  AleraDropdownField<String>(
                    value: _workspaceId,
                    labelText: 'Workspace',
                    hintText: 'Select Workspace',
                    filterable: true,
                    entries: [
                      for (final workspace in active)
                        AleraDropdownFieldEntry(
                          value: workspace.id,
                          label:
                              '${projects[workspace.projectId] ?? workspace.projectId} / ${workspace.name}',
                        ),
                    ],
                    onChanged: _selectWorkspace,
                  ),
                  const SizedBox(height: AleraTokens.space8),
                  if (access != null && !access.usable) ...[
                    const Text(
                      'Read-only history is disabled by default. On the desktop Host, run the local CLI history-mobile-access command for these IDs (24-hour grant).',
                    ),
                    SelectableText(
                      'Device ID: ${access.deviceId}\nWorkspace ID: ${access.workspaceId}',
                    ),
                    const SelectableText(
                      'alera terminal --no-start history-mobile-access --device-id DEVICE_ID --workspace-id WORKSPACE_ID --enable',
                    ),
                  ],
                  if (access?.usable == true) ...[
                    Text(
                      'Read-only access until ${access!.expiresAt!.toLocal()}',
                    ),
                    const SizedBox(height: AleraTokens.space8),
                    AleraDropdownField<String>(
                      value: _provider,
                      labelText: 'Provider',
                      entries: const [
                        AleraDropdownFieldEntry(
                          value: '',
                          label: 'All providers',
                        ),
                        AleraDropdownFieldEntry(value: 'codex', label: 'Codex'),
                        AleraDropdownFieldEntry(
                          value: 'claude',
                          label: 'Claude',
                        ),
                      ],
                      enabled: !_busy,
                      onChanged: (value) => setState(() {
                        _generation++;
                        _provider = value;
                        _result = null;
                      }),
                    ),
                    const SizedBox(height: AleraTokens.space8),
                    AleraSearchField(
                      controller: _query,
                      hintText: 'Search indexed session previews',
                      dense: true,
                      onChanged: (_) => setState(() {
                        _generation++;
                        _result = null;
                        _busy = false;
                      }),
                    ),
                    const SizedBox(height: AleraTokens.space8),
                    FilledButton(
                      onPressed:
                          _busy ||
                              _query.text.trim().isEmpty ||
                              _query.text.trim().runes.length > 256
                          ? null
                          : _search,
                      child: const Text('Search history'),
                    ),
                  ],
                  if (_error != null)
                    Padding(
                      padding: const EdgeInsets.only(top: AleraTokens.space8),
                      child: Text(_error!),
                    ),
                  if (result != null)
                    Text(
                      '${result.items.length} matches${result.scanTruncated ? ' · bounded scan; more sessions may exist' : ''}',
                    ),
                ],
              ),
            ),
            if (_busy) const LinearProgressIndicator(),
            Expanded(
              child: result == null
                  ? const Center(
                      child: Text('Choose an authorized workspace to search.'),
                    )
                  : result.items.isEmpty
                  ? const Center(child: Text('No matching sessions'))
                  : ListView.builder(
                      itemCount: result.items.length,
                      itemBuilder: (context, index) {
                        final hit = result.items[index];
                        return ListTile(
                          title: Text(
                            hit.title,
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                          ),
                          subtitle: Text(
                            [
                              hit.source.provider,
                              hit.source.accountLabel,
                              hit.goal,
                            ].where((part) => part.isNotEmpty).join(' · '),
                            maxLines: 3,
                            overflow: TextOverflow.ellipsis,
                          ),
                          trailing: const Icon(Icons.chevron_right),
                          onTap: () => _open(hit),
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

class const _MobileHistoryPreviewScreen({
  required final String hostId,
  required final MobileHistoryHit hit,
  required final DateTime expiresAt,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<_MobileHistoryPreviewScreen> createState() =>
      _MobileHistoryPreviewScreenState();
}

class _MobileHistoryPreviewScreenState
    extends ConsumerState<_MobileHistoryPreviewScreen> {
  static final _logger = Logger('MobileHistoryPreview');
  final List<MobileHistoryMessage> _messages = [];
  int? _nextBefore;
  bool _loading = true;
  String? _error;
  Timer? _expiry;
  bool _expired = false;
  static const _maxRetainedMessages = 300;

  @override
  void initState() {
    super.initState();
    _expiry = Timer(widget.expiresAt.difference(DateTime.now()), () {
      if (!mounted) return;
      setState(() {
        _expired = true;
        _messages.clear();
        _nextBefore = null;
        _loading = false;
        _error = 'History authorization expired.';
      });
    });
    unawaited(_load(null));
  }

  @override
  void dispose() {
    _expiry?.cancel();
    super.dispose();
  }

  Future<void> _load(int? before) async {
    if (_expired) return;
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      final client = await ref.read(
        workspaceClientProvider(widget.hostId).future,
      );
      if (client is! MobileAgentHistoryClient) {
        throw UnsupportedError('Host history is unavailable.');
      }
      final page = await (client as MobileAgentHistoryClient)
          .previewAgentHistory(widget.hit.source, before: before);
      if (!mounted || _expired) return;
      setState(() {
        _messages.insertAll(0, page.messages);
        _nextBefore = page.nextBefore;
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
          _error =
              'Could not verify the selected native session or authorization.';
        });
      }
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final client = ref.watch(workspaceClientProvider(widget.hostId)).value;
    final supportsRecovery = client is MobileAgentHistoryRecoveryClient &&
        (client as MobileAgentHistoryRecoveryClient).supportsAgentHistoryRecovery;
    return Scaffold(
      appBar: AppBar(
        title: const Text('Historical messages'),
        actions: [
          if (!_expired &&
              _error == null &&
              !_loading &&
              supportsRecovery)
            IconButton(
              tooltip: 'Locate or recover session',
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
        child: Column(
          children: [
            Padding(
              padding: AleraTokens.contentPadding,
              child: Text(
                '${widget.hit.source.provider} · ${widget.hit.source.accountLabel} · Read only',
              ),
            ),
            if (_loading) const LinearProgressIndicator(),
            if (_error != null)
              Padding(
                padding: AleraTokens.contentPadding,
                child: Text(_error!),
              ),
            if (_nextBefore != null && _messages.length < _maxRetainedMessages)
              TextButton(
                onPressed: _loading ? null : () => _load(_nextBefore),
                child: const Text('Load older messages'),
              ),
            if (_nextBefore != null && _messages.length >= _maxRetainedMessages)
              const Text('Reached the mobile preview limit of 300 messages.'),
            Expanded(
              child: ListView.builder(
                padding: AleraTokens.contentPadding,
                itemCount: _messages.length,
                itemBuilder: (context, index) {
                  final message = _messages[index];
                  return Card(
                    child: Padding(
                      padding: AleraTokens.contentPadding,
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            message.role == 'user' ? 'You' : 'Assistant',
                            style: Theme.of(context).textTheme.titleSmall,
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
                },
              ),
            ),
          ],
        ),
      ),
    );
  }
}
