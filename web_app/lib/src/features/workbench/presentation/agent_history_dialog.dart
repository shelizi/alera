import 'dart:async';

import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/date_text.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/application/agent_history_recovery.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/presentation/choice_dialog.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Finds earlier Claude and Codex sessions of this Host by what was said in
/// them, shows one, and goes on with it in a terminal.
class const AgentHistoryDialog({
  super.key,
  required final String runtimeId,
  required final MobileRuntimeClient client,
  required final HostCatalog? catalog,
  required final void Function(String workspaceId, {String? tabId}) onOpen,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<AgentHistoryDialog> createState() => _AgentHistoryDialogState();
}

class _AgentHistoryDialogState extends ConsumerState<AgentHistoryDialog> {
  static const _width = 920.0;
  static const _height = 640.0;
  static const _listWidth = 340.0;
  static const _besideFrom = 700.0;
  static const _longestQuery = 256;

  final _query = TextEditingController();
  String? _provider;
  MobileHistorySearchResult? _found;
  MobileHistoryHit? _chosen;
  Object? _error;
  bool _searching = false;
  bool _opening = false;

  @override
  void dispose() {
    _query.dispose();
    super.dispose();
  }

  Future<void> _search() async {
    final text = _query.text.trim();
    if (_searching || text.isEmpty) return;
    setState(() {
      _searching = true;
      _error = null;
    });
    try {
      final found = await widget.client.searchAgentHistory(
        text: text,
        provider: _provider,
      );
      _found = found;
      _chosen = null;
    } on Object catch (error) {
      _error = error;
    }
    if (mounted) setState(() => _searching = false);
  }

  Future<AgentProfileSummary?> _choose(
    List<AgentProfileSummary> profiles,
  ) async {
    if (!mounted) return null;
    final choice = await showDialog<Choice<AgentProfileSummary>>(
      context: context,
      builder: (_) => ChoiceDialog(
        title: 'Resume Session With',
        message: 'The Agent starts in a new terminal with the earlier conversation. Nothing is sent to it.',
        choices: [for (final profile in profiles) .new(profile, profile.name)],
      ),
    );
    return choice?.value;
  }

  Future<void> _open(MobileHistorySource source) async {
    setState(() => _opening = true);
    try {
      final location = await AgentHistoryRecovery(
        client: widget.client,
        runtimeId: widget.runtimeId,
        tracker: ref.read(mobileHistoryResumeTrackerProvider),
      ).open(source, choose: _choose);
      if (location == null || !mounted) return;
      Navigator.of(context).pop();
      widget.onOpen(location.source.workspaceId, tabId: location.tabId);
    } on Object catch (error) {
      if (mounted) showError(context, error);
    } finally {
      if (mounted) setState(() => _opening = false);
    }
  }

  String _place(MobileHistorySource source) {
    final workspace = widget.catalog?.workspace(source.workspaceId);
    final project = widget.catalog?.projects
        .where((project) => project.id == source.projectId)
        .firstOrNull;
    return [?project?.name, ?workspace?.name].join(' / ');
  }

  @override
  Widget build(BuildContext context) => Dialog(
    clipBehavior: .antiAlias,
    child: SizedBox(
      width: _width,
      height: _height,
      child: LayoutBuilder(
        builder: (context, box) {
          final beside = box.maxWidth >= _besideFrom;
          final chosen = _chosen;
          return Column(
            crossAxisAlignment: .stretch,
            children: [
              _header(back: !beside && chosen != null),
              const Divider(height: 1, color: AleraTokens.borderSubtle),
              Expanded(
                child: beside
                    ? Row(
                        crossAxisAlignment: .stretch,
                        children: [
                          SizedBox(width: _listWidth, child: _list()),
                          const VerticalDivider(
                            width: 1,
                            color: AleraTokens.borderSubtle,
                          ),
                          Expanded(
                            child: chosen == null
                                ? AleraEmptyState(
                                    message: context.tr(
                                      'Select a session to read it.',
                                    ),
                                  )
                                : _session(chosen),
                          ),
                        ],
                      )
                    : chosen == null
                    ? _list()
                    : _session(chosen),
              ),
            ],
          );
        },
      ),
    ),
  );

  Widget _header({required bool back}) => Padding(
    padding: const EdgeInsets.all(AleraTokens.space8),
    child: Row(
      spacing: AleraTokens.space8,
      children: [
        if (back)
          IconAction(
            tooltip: 'All Sessions',
            icon: LucideIcons.arrowLeft,
            onPressed: () => setState(() => _chosen = null),
          ),
        Expanded(
          child: TextField(
            controller: _query,
            autofocus: true,
            maxLength: _longestQuery,
            decoration: InputDecoration(
              counterText: '',
              hintText: context.tr('Search earlier Claude and Codex sessions'),
            ),
            onSubmitted: (_) => unawaited(_search()),
          ),
        ),
        DropdownButton<String?>(
          value: _provider,
          underline: const SizedBox.shrink(),
          items: [
            for (final (id, name) in const [
              (null, 'All Agents'),
              ('claude', 'Claude'),
              ('codex', 'Codex'),
            ])
              DropdownMenuItem(value: id, child: Text(context.tr(name))),
          ],
          onChanged: (provider) {
            setState(() => _provider = provider);
            unawaited(_search());
          },
        ),
        IconAction(
          tooltip: 'Close',
          icon: LucideIcons.x,
          onPressed: () => Navigator.of(context).pop(),
        ),
      ],
    ),
  );

  Widget _list() {
    final found = _found;
    if (_searching) {
      return const Center(child: ManagementSpinner.indeterminate());
    }
    if (_error case final error?) {
      return AleraEmptyState(message: context.tr(errorText(error)));
    }
    if (found == null || found.items.isEmpty) {
      return AleraEmptyState(
        icon: LucideIcons.history,
        message: context.tr(
          found == null
              ? 'Search by task, code or anything that was said.'
              : 'No sessions match.',
        ),
      );
    }
    final text = Theme.of(context).textTheme;
    final muted = text.bodySmall?.copyWith(color: AleraTokens.foregroundMuted);
    return ListView(
      children: [
        if (found.scanTruncated)
          Padding(
            padding: const EdgeInsets.all(AleraTokens.space8),
            child: Tr(
              'Only a part of the history was searched. Use more specific words.',
              style: muted,
            ),
          ),
        for (final hit in found.items)
          ListTile(
            key: ValueKey(hit.source.providerSessionId),
            dense: true,
            selected: identical(hit, _chosen),
            selectedTileColor: AleraTokens.accentSubtle,
            leading: AgentIdentityIcon(
              agentType: hit.source.provider,
              size: AleraTokens.space20,
              assetPackage: 'alera_mobile',
            ),
            title: Text(hit.title, maxLines: 2, overflow: .ellipsis),
            subtitle: Text(
              [
                _place(hit.source),
                if (hit.updatedAtMs case final at?)
                  dateTimeText(context, .fromMillisecondsSinceEpoch(at)),
              ].where((part) => part.isNotEmpty).join('\n'),
              style: muted,
            ),
            onTap: () => setState(() => _chosen = hit),
          ),
      ],
    );
  }

  Widget _session(MobileHistoryHit hit) => Column(
    crossAxisAlignment: .stretch,
    children: [
      Expanded(
        child: _Messages(
          key: ValueKey(hit.source.providerSessionId),
          client: widget.client,
          source: hit.source,
        ),
      ),
      if (widget.client.supportsAgentHistoryRecovery)
        Container(
          padding: const EdgeInsets.all(AleraTokens.space8),
          alignment: .centerRight,
          decoration: const BoxDecoration(
            border: Border(top: BorderSide(color: AleraTokens.borderSubtle)),
          ),
          child: FilledButton.icon(
            onPressed: _opening ? null : () => unawaited(_open(hit.source)),
            icon: _opening
                ? const SizedBox.square(
                    dimension: AleraTokens.space16,
                    child: ManagementSpinner.indeterminate(
                      size: AleraTokens.space16,
                      strokeWidth: AleraWebTokens.strokeThin,
                    ),
                  )
                : const Icon(LucideIcons.play, size: AleraTokens.space16),
            label: const Tr('Resume Session'),
          ),
        ),
    ],
  );
}

/// What was said in a session, the newest at the bottom.
class const _Messages({
  super.key,
  required final MobileRuntimeClient client,
  required final MobileHistorySource source,
}) extends StatefulWidget {
  @override
  State<_Messages> createState() => _MessagesState();
}

class _MessagesState extends State<_Messages> {
  List<MobileHistoryMessage> _messages = const [];
  int? _before;
  bool _busy = false;
  Object? _error;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  Future<void> _load() async {
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final page = await widget.client.previewAgentHistory(
        widget.source,
        before: _before,
      );
      _messages = [...page.messages, ..._messages];
      _before = page.nextBefore;
    } on Object catch (error) {
      _error = error;
    }
    if (mounted) setState(() => _busy = false);
  }

  @override
  Widget build(BuildContext context) {
    final style = Theme.of(context).textTheme.labelSmall;
    return ListView(
      reverse: true,
      padding: const EdgeInsets.all(AleraTokens.space16),
      children: [
        for (final message in _messages.reversed)
          Padding(
            padding: const EdgeInsets.only(bottom: AleraTokens.space16),
            child: Column(
              crossAxisAlignment: .stretch,
              spacing: AleraTokens.space4,
              children: [
                Tr(
                  message.role == 'user' ? 'You' : 'Agent',
                  style: style?.copyWith(
                    color: message.role == 'user'
                        ? AleraTokens.accent
                        : AleraTokens.foregroundMuted,
                  ),
                ),
                ManagementMarkdown(source: message.text),
              ],
            ),
          ),
        if (_error case final error?)
          Tr(
            errorText(error),
            style: const TextStyle(color: AleraTokens.error),
          ),
        if (_busy)
          const Center(child: ManagementSpinner.indeterminate())
        else if (_before != null || _error != null)
          TextButton(
            onPressed: () => unawaited(_load()),
            child: const Tr('Load Earlier Messages'),
          )
        else if (_messages.isEmpty)
          Text(context.tr('This session has no messages.')),
      ],
    );
  }
}
