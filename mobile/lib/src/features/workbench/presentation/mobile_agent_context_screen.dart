import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';

import 'dart:async';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_context.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

/// The selected owner stays fixed for the lifetime of this screen. It never
/// follows a replaced conversation merely because a Tab kept the same id.
class const MobileAgentContextScreen({
  super.key,
  required final String hostId,
  required final String title,
  required final String workspaceName,
  final MobileAgentContextOwner? owner,
  final AgentPresenceSummary? initialPresence,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<MobileAgentContextScreen> createState() =>
      _MobileAgentContextScreenState();
}

class _MobileAgentContextScreenState
    extends ConsumerState<MobileAgentContextScreen> {
  static final _logger = Logger('MobileAgentContextScreen');
  MobileAgentContextSnapshot? _snapshot;
  MobileAgentContextClient? _client;
  StreamSubscription<MobileRuntimeEvent>? _events;
  Timer? _refreshTimer;
  Timer? _pendingTimer;
  bool _loading = true;
  bool _submitting = false;
  bool _legacy = false;
  bool _refreshAgain = false;
  String? _error;
  String? _requestId;
  String? _notice;
  int _pendingChecks = 0;

  @override
  void initState() {
    super.initState();
    unawaited(_reload());
  }

  @override
  void dispose() {
    _refreshTimer?.cancel();
    _pendingTimer?.cancel();
    unawaited(_events?.cancel());
    super.dispose();
  }

  Future<void> _reload() async {
    final owner = widget.owner;
    try {
      final client = await ref.read(
        workspaceClientProvider(widget.hostId).future,
      );
      if (!mounted) return;
      if (owner == null ||
          client is! MobileAgentContextClient ||
          !(client as MobileAgentContextClient).supportsAgentContext) {
        setState(() {
          _legacy = true;
          _loading = false;
          _snapshot = null;
        });
        return;
      }
      if (!identical(_client, client)) {
        await _events?.cancel();
        if (!mounted) return;
        _events = null;
      }
      _client = client as MobileAgentContextClient;
      _events ??= client.events.listen((event) {
        if (event.name == 'agentPresenceChanged' ||
            event.name == 'workspaceTabsChanged') {
          _refreshTimer?.cancel();
          _refreshTimer = Timer(const Duration(milliseconds: 250), _refresh);
        }
      });
      final result = await _client!.loadAgentContext(owner);
      if (!mounted) return;
      if (!owner.matches(result.owner)) {
        throw StateError('Agent Context owner changed.');
      }
      setState(() {
        _snapshot = result;
        _error = null;
        _loading = false;
        final id = _requestId;
        if (id != null) {
          for (final item in result.results) {
            if (item.requestId == id) {
              _notice = item.status == 'succeeded'
                  ? 'Summary saved.'
                  : 'Summary failed: ${item.message}';
              _requestId = null;
              break;
            }
          }
        }
      });
      _schedulePendingCheck();
    } on Object catch (error, trace) {
      // Never log prompts, summaries or the returned payload.
      _logger.warning(
        'Could not load scoped Agent Context (${error.runtimeType})',
        null,
        trace,
      );
      if (mounted) {
        setState(() {
          _snapshot = null;
          _loading = false;
          _error = 'Could not confirm the selected Agent Context. Refresh or reopen the Agent.';
        });
      }
      _pendingTimer?.cancel();
    } finally {
      if (mounted && _refreshAgain && !_loading) {
        _refreshAgain = false;
        _refreshTimer?.cancel();
        _refreshTimer = Timer(const Duration(milliseconds: 250), _refresh);
      }
    }
  }

  void _refresh() {
    if (!mounted || _legacy) return;
    if (_loading) {
      _refreshAgain = true;
      return;
    }
    setState(() => _loading = true);
    unawaited(_reload());
  }

  void _schedulePendingCheck() {
    _pendingTimer?.cancel();
    if (_requestId != null || (_snapshot?.jobs.isNotEmpty ?? false)) {
      // Poll only while this visible screen has pending work; avoid a lost
      // request after a Host restart causing indefinite network traffic.
      if (_pendingChecks < 60) {
        _pendingChecks++;
        _pendingTimer = Timer(const Duration(seconds: 2), _refresh);
      } else if (_requestId != null) {
        setState(
          () => _notice = 'Summary status not confirmed. Refresh manually; do not submit a duplicate.',
        );
      }
    } else {
      _pendingChecks = 0;
    }
  }

  Future<void> _summarize({required bool overall, String? reportAt}) async {
    final snapshot = _snapshot;
    final client = _client;
    if (snapshot == null ||
        client == null ||
        _submitting ||
        _loading ||
        _requestId != null ||
        snapshot.jobs.isNotEmpty) {
      return;
    }
    setState(() => _submitting = true);
    try {
      final approved = await showDialog<bool>(
        context: context,
        builder: (_) => AleraConfirmDialog(
          title: mobileText(
            context,
            overall ? 'Generate overall summary' : 'Generate report summary',
          ),
          message: mobileText(
            context,
            'Use the Host configured AI Assist model to summarize this retained Agent report? This may use your provider quota.',
          ),
          confirmLabel: mobileText(context, 'Generate'),
          cancelLabel: mobileText(context, 'Cancel'),
        ),
      );
      if (!mounted || approved != true) return;
      final current = _snapshot;
      if (_loading ||
          current == null ||
          current.summaryGuard != snapshot.summaryGuard ||
          !snapshot.owner.matches(current.owner)) {
        setState(
          () => _notice =
              'Context changed. Review the current report and try again.',
        );
        return;
      }
      final requestId = await client.summarizeAgentContext(
        snapshot,
        overall: overall,
        reportAt: reportAt,
      );
      if (!mounted) return;
      setState(() {
        _requestId = requestId;
        _pendingChecks = 0;
        _notice = 'Summary queued on Host.';
      });
      _refresh();
    } on Object catch (error, trace) {
      _logger.warning(
        'Agent summary request not confirmed (${error.runtimeType})',
        null,
        trace,
      );
      if (mounted) {
        setState(
          () => _notice = 'Summary not confirmed. Check Host AI Assist settings and refresh before retrying.',
        );
        _refresh();
      }
    } finally {
      if (mounted) setState(() => _submitting = false);
    }
  }

  Widget _section(String title, String value) => Padding(
    padding: const EdgeInsets.only(bottom: AleraTokens.space16),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(title, style: Theme.of(context).textTheme.titleSmall),
        const SizedBox(height: AleraTokens.space4),
        SelectableText(value),
      ],
    ),
  );

  @override
  Widget build(BuildContext context) {
    final snapshot = _snapshot;
    final presence = widget.initialPresence;
    final overview =
        snapshot?.overview ?? (_legacy ? presence?.contextOverview : null);
    final busy =
        _loading ||
        _submitting ||
        _requestId != null ||
        (snapshot?.jobs.isNotEmpty ?? false);
    final canSummarize =
        snapshot?.summaryGuard != null && overview?.hasReport == true;
    return Scaffold(
      appBar: AppBar(
        title: Text(
          mobileText(context, '{title} · Context', {'title': widget.title}),
          overflow: TextOverflow.ellipsis,
        ),
        actions: [
          if (!_legacy)
            IconButton(
              tooltip: mobileText(context, 'Refresh Agent Context'),
              onPressed: _loading ? null : _refresh,
              icon: const Icon(Icons.refresh),
            ),
          TextButton(
            onPressed: () => Navigator.of(context).pop(),
            child: const MobileText('Close'),
          ),
        ],
      ),
      body: SafeArea(
        child: Column(
          children: [
            if (_loading) const LinearProgressIndicator(),
            Expanded(
              child: ListView(
                padding: AleraTokens.contentPadding,
                children: [
                  Text(
                    widget.workspaceName,
                    style: Theme.of(context).textTheme.labelLarge,
                  ),
                  const SizedBox(height: AleraTokens.space12),
                  if (_error != null)
                    Text(
                      _error!,
                      style: TextStyle(
                        color: Theme.of(context).colorScheme.error,
                      ),
                    ),
                  if (_legacy)
                    const Padding(
                      padding: EdgeInsets.only(bottom: AleraTokens.space12),
                      child: MobileText(
                        'Live snapshot · Host checkpoint and summary actions are unavailable.',
                      ),
                    ),
                  if (_notice != null)
                    Padding(
                      padding: const EdgeInsets.only(
                        bottom: AleraTokens.space12,
                      ),
                      child: Text(_notice!),
                    ),
                  if (snapshot?.jobs.isNotEmpty == true)
                    MobileText(
                      '{count} summary jobs pending',
                      values: {'count': snapshot!.jobs.length},
                    ),
                  if (overview != null) ...[
                    if (overview.initialGoal.isNotEmpty)
                      _section('Initial goal', overview.initialGoal)
                    else if (overview.goal.isNotEmpty)
                      _section('Goal', overview.goal),
                    if (overview.currentFocus.isNotEmpty)
                      _section('Current focus', overview.currentFocus),
                    if (overview.progress.isNotEmpty)
                      _section('Latest report', overview.progress),
                    if ((overview.reportSummary ?? '').isNotEmpty)
                      _section(
                        'Latest report summary',
                        overview.reportSummary!,
                      ),
                    if ((overview.overallSummary ?? '').isNotEmpty)
                      _section('Overall summary', overview.overallSummary!),
                    if (canSummarize)
                      Align(
                        alignment: Alignment.centerLeft,
                        child: OutlinedButton.icon(
                          icon: const Icon(Icons.auto_awesome_outlined),
                          onPressed: busy
                              ? null
                              : () => _summarize(overall: true),
                          label: MobileText(
                            overview.overallSummary == null
                                ? 'Generate overall summary'
                                : 'Regenerate overall summary',
                          ),
                        ),
                      ),
                    if (overview.timeline.isNotEmpty) ...[
                      const SizedBox(height: AleraTokens.space16),
                      MobileText(
                        'Recent milestones',
                        style: Theme.of(context).textTheme.titleSmall,
                      ),
                      for (final (index, event) in overview.timeline.indexed)
                        ExpansionTile(
                          key: ValueKey(
                            'milestone-${event.kind}-${event.at}-$index',
                          ),
                          title: MobileText(
                            event.kind == 'report'
                                ? 'Report'
                                : event.kind == 'goal'
                                ? 'Goal'
                                : 'Instruction',
                          ),
                          subtitle: Text(
                            event.summary ?? event.text,
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                          ),
                          children: [
                            Padding(
                              padding: AleraTokens.contentPadding,
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                children: [
                                  Text(
                                    DateTime.tryParse(event.at)
                                            ?.toLocal()
                                            .toString() ??
                                        event.at,
                                  ),
                                  _section('Original excerpt', event.text),
                                  if (event.summary != null)
                                    _section('Report summary', event.summary!),
                                  if (canSummarize && event.kind == 'report')
                                    OutlinedButton(
                                      onPressed: busy
                                          ? null
                                          : () => _summarize(
                                              overall: false,
                                              reportAt: event.at,
                                            ),
                                      child: Text(
                                        event.summary == null
                                            ? 'Generate report summary'
                                            : 'Regenerate report summary',
                                      ),
                                    ),
                                ],
                              ),
                            ),
                          ],
                        ),
                    ],
                  ],
                  if (_legacy && presence != null) ...[
                    for (final field in [
                      ('Current prompt', presence.prompt),
                      ('Current tool', presence.toolName ?? ''),
                      ('Tool input', presence.toolInput ?? ''),
                      ('Latest response', presence.lastAssistantMessage ?? ''),
                    ])
                      if (field.$2.trim().isNotEmpty)
                        _section(field.$1, field.$2),
                  ],
                  if (!_loading &&
                      _error == null &&
                      (overview == null || overview.isEmpty) &&
                      (!_legacy ||
                          presence == null ||
                          (presence.prompt.isEmpty &&
                              (presence.lastAssistantMessage ?? '').isEmpty)))
                    const MobileText('No Agent Context reported.'),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
