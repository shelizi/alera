import 'dart:async';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/features/management_agent/application/management_bot_navigation.dart';
import 'package:alera/src/features/management_agent/application/management_bot_worktree.dart';
import 'package:alera/src/features/management_agent/application/management_bots_store.dart';
import 'package:alera/src/features/management_agent/presentation/management_bot_worktree_picker.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:uuid/uuid.dart';

class ManagementBotsPane extends ConsumerWidget {
  const ManagementBotsPane({
    super.key,
    required this.store,
    required this.navigation,
    this.worktrees = const [],
    this.isCurrentWorktree,
    this.onOpenWorktree,
    this.sidebarListMaxHeight,
  });
  final ManagementBotsRepository store;
  final ManagementBotNavigation navigation;
  final List<ManagementBotWorktreeChoice> worktrees;
  final bool Function(ManagementBotWorktree)? isCurrentWorktree;
  final Future<bool> Function(ManagementBotWorktree)? onOpenWorktree;

  /// A non-null height embeds a bounded, collapsible section above Projects.
  final double? sidebarListMaxHeight;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final host = ref.watch(runtimeHostClientProvider);
    return _ManagementBotsView(
      key: ObjectKey(host),
      store: store,
      client: ManagementAgentClient(host.runtimeRequest),
      worktrees: worktrees,
      sidebarListMaxHeight: sidebarListMaxHeight,
      isCurrentWorktree: isCurrentWorktree == null
          ? null
          : (target) =>
                identical(ref.read(runtimeHostClientProvider), host) &&
                isCurrentWorktree!(target),
      onOpenWorktree: onOpenWorktree == null
          ? null
          : (target) async =>
                identical(ref.read(runtimeHostClientProvider), host) &&
                await onOpenWorktree!(target),
      onOpen: (id) {
        if (identical(ref.read(runtimeHostClientProvider), host)) {
          navigation.open(host, id);
        }
      },
    );
  }
}

typedef _NewSession = ({
  String botId,
  String id,
  String provider,
  String title,
});

class _ManagementBotsView extends StatefulWidget {
  const _ManagementBotsView({
    super.key,
    required this.store,
    required this.client,
    required this.onOpen,
    required this.worktrees,
    required this.isCurrentWorktree,
    required this.onOpenWorktree,
    required this.sidebarListMaxHeight,
  });

  final ManagementBotsRepository store;
  final ManagementAgentClient client;
  final ValueChanged<String> onOpen;
  final List<ManagementBotWorktreeChoice> worktrees;
  final bool Function(ManagementBotWorktree)? isCurrentWorktree;
  final Future<bool> Function(ManagementBotWorktree)? onOpenWorktree;
  final double? sidebarListMaxHeight;

  @override
  State<_ManagementBotsView> createState() => _ManagementBotsViewState();
}

class _ManagementBotsViewState extends State<_ManagementBotsView> {
  List<ManagementBot> _bots = const [];
  Map<String, ManagementJson> _sessions = const {};
  String? _selected;
  bool _showArchived = false;
  bool _sectionExpanded = true;
  bool _loaded = false;
  bool _sessionReady = false;
  bool _busy = false;
  bool _dialogOpen = false;
  String? _error;
  _NewSession? _pending;

  ManagementBot? get _bot => _bots.where((b) => b.id == _selected).firstOrNull;

  @override
  void initState() {
    super.initState();
    if (widget.sidebarListMaxHeight == null) {
      unawaited(_refresh());
    } else {
      // Mounting Projects must not wait on the Host or open a conversation.
      unawaited(
        _run(
          _loadProfiles,
          'Could not load local Bots. No saved data was replaced.',
        ),
      );
    }
  }

  Future<void> _run(Future<void> Function() action, String failure) async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await action();
    } catch (_) {
      if (mounted) setState(() => _error = failure);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<T?> _dialog<T>(WidgetBuilder builder) async {
    setState(() => _dialogOpen = true);
    try {
      return await showDialog<T>(context: context, builder: builder);
    } finally {
      if (mounted) setState(() => _dialogOpen = false);
    }
  }

  Future<void> _loadProfiles() async {
    if (_loaded) return;
    final loaded = await widget.store.load();
    if (!mounted) return;
    setState(() {
      _loaded = true;
      _bots = loaded;
      if (widget.sidebarListMaxHeight == null) {
        _selected ??= loaded.where((bot) => !bot.archived).firstOrNull?.id;
      }
    });
  }

  Future<void> _refresh() => _run(
    () async {
      await _loadProfiles();
      if (!mounted) return;
      await _loadSessions();
    },
    _loaded
        ? 'Could not verify Host sessions. Try Refresh.'
        : 'Could not load local Bots. No saved data was replaced.',
  );

  Future<void> _loadSessions() async {
    if (mounted) setState(() => _sessionReady = false);
    final rows = await widget.client.sessions(includeArchived: true);
    if (!mounted) return;
    final verified = <String, ManagementJson>{};
    final seen = <String>{};
    for (final row in rows) {
      final record = _record(row);
      final id = record['id'];
      if (id is! String || !ManagementBot.validId(id)) continue;
      if (seen.add(id)) {
        verified[id] = row;
      } else {
        verified.remove(id);
      }
    }
    setState(() {
      _sessions = verified;
      _sessionReady = true;
    });
  }

  Future<void> _save(List<ManagementBot> next, String? selected) async {
    await widget.store.save(next);
    if (!mounted) return;
    setState(() {
      _bots = List.unmodifiable(next);
      _selected = selected;
    });
  }

  List<ManagementBot> _replace(ManagementBot bot) => [
    for (final item in _bots) item.id == bot.id ? bot : item,
  ];

  Future<void> _editBot([ManagementBot? original]) => _run(() async {
    final result = await _dialog<({String name, String purpose})>(
      (context) => _BotDetailsDialog(original: original),
    );
    if (!mounted || result == null) return;
    final bot =
        original?.copyWith(name: result.name, purpose: result.purpose) ??
        ManagementBot(
          id: const Uuid().v4(),
          name: result.name,
          purpose: result.purpose,
        );
    await _save(original == null ? [..._bots, bot] : _replace(bot), bot.id);
  }, 'Could not save the Bot.');

  void _setShowArchived(bool value) {
    setState(() {
      _showArchived = value;
      if (!value && _bot?.archived == true) {
        _selected = _bots.where((bot) => !bot.archived).firstOrNull?.id;
      }
    });
  }

  Future<void> _selectBotHome(ManagementBot bot) async {
    setState(() => _selected = bot.id);
    // A Bot's first linked conversation is its home. Never fall back to a
    // different session if the exact home is no longer available.
    if (bot.archived || bot.sessionIds.isEmpty) return;
    final id = bot.sessionIds.first;
    await _run(() async {
      await _loadSessions();
      if (!mounted) return;
      final row = _sessions[id];
      if (row == null || _record(row)['archived'] == true) {
        setState(() => _error = context.tr('Home session is not available.'));
        return;
      }
      widget.onOpen(id);
    }, context.tr('Could not verify the home session.'));
  }

  Future<void> _archive(ManagementBot bot) => _run(() async {
    final updated = bot.copyWith(archived: !bot.archived);
    final next = _replace(updated);
    await _save(
      next,
      updated.archived && !_showArchived
          ? next.where((item) => !item.archived).firstOrNull?.id
          : updated.id,
    );
  }, 'Could not change the Bot archive state.');

  Future<void> _unlink(ManagementBot bot, String id) => _run(() async {
    await _save(
      _replace(
        bot.copyWith(
          sessionIds: [...bot.sessionIds]..remove(id),
          worktreesBySession: {...bot.worktreesBySession}..remove(id),
        ),
      ),
      bot.id,
    );
  }, 'Could not remove the local link. The Host session was not changed.');

  Future<void> _chooseWorktree(
    ManagementBot bot,
    String sessionId,
  ) => _run(() async {
    final choice = await _dialog<ManagementBotWorktreeSelection>(
      (_) => ManagementBotWorktreePicker(
        choices: widget.worktrees,
        saved: bot.worktreesBySession[sessionId],
      ),
    );
    if (!mounted || choice == null) return;
    final targets = {...bot.worktreesBySession};
    final target = choice.target;
    if (target == null) {
      targets.remove(sessionId);
    } else {
      if (widget.isCurrentWorktree?.call(target) != true) {
        setState(() => _error = context.tr('Worktree is no longer available.'));
        return;
      }
      targets[sessionId] = target;
    }
    await _save(_replace(bot.copyWith(worktreesBySession: targets)), bot.id);
  }, context.tr('Could not save the worktree destination.'));

  Widget _worktreeActions(ManagementBot bot, String sessionId) {
    final target = bot.worktreesBySession[sessionId];
    final choice = target == null
        ? null
        : resolveManagementBotWorktree(widget.worktrees, target);
    return ManagementBotWorktreeActions(
      sessionId: sessionId,
      target: target,
      choice: choice,
      onChoose: !_busy && _sessionReady && !bot.archived
          ? () => unawaited(_chooseWorktree(bot, sessionId))
          : null,
      onOpen:
          !_busy &&
              _sessionReady &&
              !bot.archived &&
              target != null &&
              choice != null
          ? () => unawaited(
              _run(() async {
                final opened = await widget.onOpenWorktree?.call(target);
                if (mounted && opened != true) {
                  setState(
                    () =>
                        _error = context.tr('Worktree is no longer available.'),
                  );
                }
              }, context.tr('Could not open the worktree.')),
            )
          : null,
    );
  }

  Future<void> _link(ManagementBot bot) => _run(() async {
    await _loadSessions();
    if (!mounted) return;
    final claimed = _bots.expand((bot) => bot.sessionIds).toSet();
    final choices = [
      for (final row in _sessions.entries)
        if (!claimed.contains(row.key) &&
            _record(row.value)['archived'] != true)
          row,
    ];
    final id = await _dialog<String>(
      (context) => SimpleDialog(
        title: const Text('Link existing session'),
        children: [
          if (choices.isEmpty)
            const Padding(
              padding: EdgeInsets.all(16),
              child: Text('No unlinked active Management Agent sessions.'),
            ),
          for (final row in choices)
            SimpleDialogOption(
              onPressed: () => Navigator.pop(context, row.key),
              child: Text(_title(row.value)),
            ),
        ],
      ),
    );
    if (!mounted || id == null) return;
    await _save(
      _replace(bot.copyWith(sessionIds: [...bot.sessionIds, id])),
      bot.id,
    );
  }, 'Could not verify or link the session.');

  Future<void> _create(ManagementBot bot) => _run(
    () async {
      final pending = _pending;
      if (pending != null) {
        if (pending.botId == bot.id) await _completeCreate(pending);
        return;
      }
      final rows = await widget.client.providers();
      if (!mounted) return;
      final providers = {
        for (final row in rows)
          if (row['available'] == true && row['provider'] is String)
            row['provider'] as String,
      }.toList()..sort();
      if (providers.isEmpty) {
        setState(() => _error = 'No available Management Agent providers.');
        return;
      }
      final choice = await _dialog<({String title, String provider})>(
        (context) =>
            _SessionDetailsDialog(defaultTitle: bot.name, providers: providers),
      );
      if (!mounted || choice == null) return;
      final ticket = (
        botId: bot.id,
        id: const Uuid().v4(),
        provider: choice.provider,
        title: choice.title,
      );
      // Reserve the original ID before sending a create request. The Host
      // creates a stopped record and the sidebar never calls start or prompt.
      await _save(
        _replace(bot.copyWith(sessionIds: [...bot.sessionIds, ticket.id])),
        bot.id,
      );
      if (!mounted) return;
      setState(() => _pending = ticket);
      await _completeCreate(ticket);
    },
    'Session creation could not be verified. Refresh or retry the same request.',
  );

  Future<void> _completeCreate(_NewSession ticket) async {
    final result = await widget.client.createSession(
      id: ticket.id,
      provider: ticket.provider,
      title: ticket.title,
      mcpEnabled: false,
    );
    if (_record(result)['id'] != ticket.id) {
      throw const FormatException('Management session identity mismatch.');
    }
    if (!mounted) return;
    setState(() {
      _sessions = {..._sessions, ticket.id: result};
      _sessionReady = true;
      _pending = null;
    });
    widget.onOpen(ticket.id);
  }

  static ManagementJson _record(ManagementJson row) =>
      row['record'] is Map ? managementJson(row['record']) : const {};
  static ManagementJson _live(ManagementJson row) =>
      row['live'] is Map ? managementJson(row['live']) : const {};
  static String _title(ManagementJson row) {
    final title = _record(row)['title'];
    return title is String ? title : 'Management Agent session';
  }

  @override
  Widget build(BuildContext context) {
    final bot = _bot;
    final pending = _pending;
    final sidebarMaxHeight = widget.sidebarListMaxHeight;
    if (sidebarMaxHeight != null) {
      return Material(
        type: MaterialType.transparency,
        child: _sidebarSection(sidebarMaxHeight),
      );
    }
    return ListView(
      key: const Key('management-bots-pane'),
      padding: const EdgeInsets.all(10),
      children: [
        const Text('Bots', style: TextStyle(fontWeight: FontWeight.bold)),
        const Text('Global to this local Host, separate from Projects.'),
        if (widget.isCurrentWorktree != null)
          Text(
            context.tr(
              'Saved worktrees are for navigation only. They do not change where an Agent runs.',
            ),
          ),
        Wrap(
          spacing: 4,
          children: [
            TextButton(
              key: const Key('management-bot-add'),
              onPressed: _loaded && !_busy && _bots.length < 100
                  ? () => unawaited(_editBot())
                  : null,
              child: const Text('New Bot'),
            ),
            TextButton(
              onPressed: _busy ? null : () => unawaited(_refresh()),
              child: const Text('Refresh'),
            ),
            FilterChip(
              label: const Text('Show archived'),
              selected: _showArchived,
              onSelected: _busy ? null : _setShowArchived,
            ),
          ],
        ),
        if (_busy && !_dialogOpen) const LinearProgressIndicator(),
        if (_error != null)
          Text(
            _error!,
            style: TextStyle(color: Theme.of(context).colorScheme.error),
          ),
        ..._botRows(),
        if (bot != null) ..._botDetails(bot, pending),
      ],
    );
  }

  Iterable<ManagementBot> get _visibleBots =>
      _bots.where((bot) => _showArchived || !bot.archived);

  Widget _botRow(ManagementBot profile, {required bool sidebar}) => ListTile(
    key: ValueKey('management-bot-${profile.id}'),
    contentPadding: sidebar
        ? const EdgeInsets.symmetric(horizontal: 6)
        : EdgeInsets.zero,
    dense: true,
    visualDensity: sidebar ? VisualDensity.compact : null,
    minLeadingWidth: sidebar ? 16 : null,
    selected: profile.id == _selected,
    selectedTileColor: sidebar
        ? Theme.of(context).colorScheme.primaryContainer.withValues(alpha: 0.35)
        : null,
    shape: sidebar
        ? RoundedRectangleBorder(borderRadius: BorderRadius.circular(6))
        : null,
    leading: Icon(
      profile.archived ? Icons.archive_outlined : Icons.smart_toy_outlined,
      size: sidebar ? 16 : null,
    ),
    title: Text(profile.name, maxLines: 1, overflow: TextOverflow.ellipsis),
    onTap: _busy
        ? null
        : sidebar
        ? () => unawaited(_selectBotHome(profile))
        : () => setState(() => _selected = profile.id),
  );

  List<Widget> _botRows() => [
    for (final profile in _visibleBots) _botRow(profile, sidebar: false),
  ];

  List<Widget> _botDetails(ManagementBot bot, _NewSession? pending) => [
    const Divider(),
    if (bot.purpose.isNotEmpty) SelectableText(bot.purpose),
    Wrap(
      spacing: 4,
      children: [
        TextButton(
          onPressed: _busy ? null : () => unawaited(_editBot(bot)),
          child: const Text('Edit Bot'),
        ),
        TextButton(
          onPressed: _busy ? null : () => unawaited(_archive(bot)),
          child: Text(bot.archived ? 'Restore Bot' : 'Archive Bot'),
        ),
        if (!bot.archived) ...[
          TextButton(
            key: const Key('management-bot-new-session'),
            onPressed: _busy || (pending != null && pending.botId != bot.id)
                ? null
                : () => unawaited(_create(bot)),
            child: Text(
              pending?.botId == bot.id ? 'Retry same session' : 'New session',
            ),
          ),
          TextButton(
            onPressed: _busy ? null : () => unawaited(_link(bot)),
            child: const Text('Link existing session'),
          ),
        ],
      ],
    ),
    for (final id in bot.sessionIds)
      if (_sessions[id] case final row?) ...[
        ListTile(
          key: ValueKey('management-bot-session-$id'),
          contentPadding: EdgeInsets.zero,
          dense: true,
          title: Text(
            _title(row),
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
          ),
          subtitle: Text(
            [
              if (_record(row)['provider'] case final String provider) provider,
              if (_live(row)['pendingApprovals'] case final int n when n > 0)
                '$n pending',
              if (_record(row)['archived'] == true) 'Archived session',
            ].join(' · '),
          ),
          onTap: _sessionReady && !_busy ? () => widget.onOpen(id) : null,
          trailing: IconButton(
            tooltip: 'Unlink session (does not delete it)',
            icon: const Icon(Icons.link_off),
            onPressed: _busy ? null : () => unawaited(_unlink(bot, id)),
          ),
        ),
        if (widget.isCurrentWorktree != null) _worktreeActions(bot, id),
      ] else
        ListTile(
          dense: true,
          title: const Text('Unverified Host session'),
          trailing: IconButton(
            tooltip: 'Remove unverified link',
            icon: const Icon(Icons.link_off),
            onPressed: _busy || pending?.id == id
                ? null
                : () => unawaited(_unlink(bot, id)),
          ),
        ),
    if (bot.sessionIds.any((id) => !_sessions.containsKey(id)))
      const Text('Unverified links are not opened. Refresh to check the Host.'),
    if (bot.sessionIds.isEmpty) const Text('No linked sessions yet.'),
  ];

  Widget _sidebarSection(double maxHeight) {
    final theme = Theme.of(context);
    final canAdd = _loaded && !_busy && _bots.length < 100;
    final visible = _visibleBots.toList(growable: false);
    return Column(
      key: const Key('sidebar-bots-section'),
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 6),
          child: Row(
            children: [
              Expanded(
                child: Semantics(
                  header: true,
                  expanded: _sectionExpanded,
                  child: TextButton.icon(
                    key: const Key('sidebar-bots-collapse'),
                    style: TextButton.styleFrom(
                      alignment: Alignment.centerLeft,
                      padding: const EdgeInsets.symmetric(horizontal: 4),
                      minimumSize: const Size(0, 34),
                      tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                      textStyle: theme.textTheme.labelMedium,
                    ),
                    onPressed: () =>
                        setState(() => _sectionExpanded = !_sectionExpanded),
                    icon: Icon(
                      _sectionExpanded
                          ? Icons.expand_more
                          : Icons.chevron_right,
                      size: 16,
                    ),
                    label: Text(
                      context.tr('Bots'),
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
                ),
              ),
              IconButton(
                key: const Key('management-bot-add'),
                tooltip: context.tr('New Bot'),
                icon: const Icon(Icons.add, size: 17),
                visualDensity: VisualDensity.compact,
                onPressed: canAdd
                    ? () {
                        if (!_sectionExpanded)
                          setState(() => _sectionExpanded = true);
                        unawaited(_editBot());
                      }
                    : null,
              ),
              PopupMenuButton<String>(
                key: const Key('sidebar-bots-more'),
                tooltip: context.tr('Bot options'),
                icon: const Icon(Icons.more_horiz, size: 17),
                enabled: !_busy,
                onSelected: (action) {
                  if (action == 'refresh') unawaited(_refresh());
                  if (action == 'archived') _setShowArchived(!_showArchived);
                },
                itemBuilder: (context) => [
                  PopupMenuItem(
                    value: 'refresh',
                    child: Text(context.tr('Refresh')),
                  ),
                  CheckedPopupMenuItem(
                    value: 'archived',
                    checked: _showArchived,
                    child: Text(context.tr('Show archived')),
                  ),
                ],
              ),
            ],
          ),
        ),
        if (_sectionExpanded && maxHeight > 0)
          ConstrainedBox(
            constraints: BoxConstraints(maxHeight: maxHeight),
            child: ListView(
              key: const Key('sidebar-bots-scroll'),
              shrinkWrap: true,
              primary: false,
              padding: const EdgeInsets.fromLTRB(6, 0, 6, 4),
              children: [
                if (!_loaded && _busy)
                  Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 6),
                    child: Text(context.tr('Loading Bots…')),
                  ),
                if (_error != null)
                  Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 6),
                    child: Text(
                      _error!,
                      style: TextStyle(color: theme.colorScheme.error),
                    ),
                  ),
                if (_loaded && visible.isEmpty)
                  Padding(
                    padding: const EdgeInsets.fromLTRB(6, 2, 6, 6),
                    child: Text(
                      context.tr('No Bots yet.'),
                      style: theme.textTheme.bodySmall,
                    ),
                  ),
                for (final profile in visible) ...[
                  _botRow(profile, sidebar: true),
                  if (profile.id == _selected)
                    for (final child in _botDetails(profile, _pending))
                      Padding(
                        padding: const EdgeInsets.only(left: 16),
                        child: child,
                      ),
                ],
              ],
            ),
          ),
      ],
    );
  }
}

class _BotDetailsDialog extends StatefulWidget {
  const _BotDetailsDialog({this.original});
  final ManagementBot? original;

  @override
  State<_BotDetailsDialog> createState() => _BotDetailsDialogState();
}

class _BotDetailsDialogState extends State<_BotDetailsDialog> {
  late final _name = TextEditingController(text: widget.original?.name ?? '');
  late final _purpose = TextEditingController(
    text: widget.original?.purpose ?? '',
  );

  @override
  void dispose() {
    _name.dispose();
    _purpose.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: Text(widget.original == null ? 'New Bot' : 'Edit Bot'),
    content: Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        TextField(
          key: const Key('management-bot-name'),
          controller: _name,
          autofocus: true,
          maxLength: 80,
          decoration: const InputDecoration(labelText: 'Name'),
          onChanged: (_) => setState(() {}),
        ),
        TextField(
          key: const Key('management-bot-purpose'),
          controller: _purpose,
          maxLength: 500,
          minLines: 2,
          maxLines: 3,
          decoration: const InputDecoration(
            labelText: 'Purpose (local note; not sent to the Agent)',
          ),
        ),
      ],
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: const Text('Cancel'),
      ),
      FilledButton(
        onPressed: _name.text.trim().isEmpty
            ? null
            : () => Navigator.pop(context, (
                name: _name.text.trim(),
                purpose: _purpose.text.trim(),
              )),
        child: const Text('Save Bot'),
      ),
    ],
  );
}

class _SessionDetailsDialog extends StatefulWidget {
  const _SessionDetailsDialog({
    required this.defaultTitle,
    required this.providers,
  });
  final String defaultTitle;
  final List<String> providers;

  @override
  State<_SessionDetailsDialog> createState() => _SessionDetailsDialogState();
}

class _SessionDetailsDialogState extends State<_SessionDetailsDialog> {
  late final _title = TextEditingController(text: widget.defaultTitle);
  String? _provider;

  @override
  void dispose() {
    _title.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const Text('New session'),
    content: Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        TextField(
          controller: _title,
          maxLength: 80,
          decoration: const InputDecoration(labelText: 'Session title'),
          onChanged: (_) => setState(() {}),
        ),
        DropdownButtonFormField<String>(
          key: const Key('management-bot-session-provider'),
          decoration: const InputDecoration(labelText: 'Available provider'),
          items: [
            for (final provider in widget.providers)
              DropdownMenuItem(value: provider, child: Text(provider)),
          ],
          onChanged: (value) => setState(() => _provider = value),
        ),
        const Text('Creates a stopped session with MCP disabled.'),
      ],
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: const Text('Cancel'),
      ),
      FilledButton(
        onPressed: _provider == null || _title.text.trim().isEmpty
            ? null
            : () => Navigator.pop(context, (
                title: _title.text.trim(),
                provider: _provider!,
              )),
        child: const Text('Create session'),
      ),
    ],
  );
}
