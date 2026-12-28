import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'management_bot_labels.dart';
import 'management_localizations.dart';
import 'management_project_filter.dart';
import 'management_room_board.dart';
import 'management_room_message_line.dart';
import 'management_rooms_controller.dart';

/// What was looked for, kept while the group chat is open.
class ManagementRoomSearchState {
  final text = TextEditingController();
  ManagementRoomSearchAuthor? author;

  /// Null for all projects.
  String? project;
  _Time time = _Time.any;
  DateTimeRange? dates;

  /// What was found, for which question, and how far it was read.
  List<ManagementRoomMessage>? found;
  bool hasMore = false;
  Object? asked;
  double offset = 0;

  void dispose() => text.dispose();
}

enum _Time {
  any('Any Time'),
  today('Today'),
  week('Last 7 Days'),
  month('Last 30 Days'),
  dates('Choose Dates…');

  _Time(this.label);
  final String label;
}

/// Finds messages by their words, author, project and time, in place of the
/// messages.
class ManagementRoomSearch extends StatefulWidget {
  const ManagementRoomSearch({
    super.key,
    required this.rooms,
    required this.state,
    required this.touch,
    required this.onOpen,
    required this.onClose,
  });
  final ManagementRoomsController rooms;
  final ManagementRoomSearchState state;
  final bool touch;
  final ValueChanged<ManagementRoomMessage> onOpen;
  final VoidCallback onClose;

  @override
  State<ManagementRoomSearch> createState() => _ManagementRoomSearchState();
}

class _ManagementRoomSearchState extends State<ManagementRoomSearch> {
  late final ScrollController _results = ScrollController(
    initialScrollOffset: _state.offset,
  )..addListener(() => _state.offset = _results.offset);
  bool _failed = false;
  bool _loading = false;

  /// Only the answer to the last question counts.
  int _request = 0;
  Timer? _typing;

  ManagementRoomSearchState get _state => widget.state;
  String get _text => _state.text.text.trim();

  @override
  void initState() {
    super.initState();
    // Whoever comes back from a result goes on with the others.
    if (_state.found == null || _state.asked != _question) {
      unawaited(_search());
    }
  }

  @override
  void dispose() {
    _typing?.cancel();
    _results.dispose();
    super.dispose();
  }

  (DateTime?, DateTime?) get _range {
    final now = DateTime.now();
    DateTime back(int days) => DateTime(now.year, now.month, now.day - days);
    return switch (_state.time) {
      _Time.any => (null, null),
      _Time.today => (back(0), null),
      _Time.week => (back(6), null),
      _Time.month => (back(29), null),
      // The last chosen day belongs to it.
      _Time.dates => (
        _state.dates?.start,
        switch (_state.dates?.end) {
          final end? => DateTime(end.year, end.month, end.day + 1),
          null => null,
        },
      ),
    };
  }

  Object get _question =>
      (_text, _state.author, _state.project, _range.$1, _range.$2);

  void _typed(String _) {
    _typing?.cancel();
    _typing = Timer(const Duration(milliseconds: 250), _search);
    setState(() {});
  }

  Future<void> _search({bool more = false}) async {
    _typing?.cancel();
    final request = ++_request;
    final (from, until) = _range;
    if (_text.isEmpty &&
        _state.author == null &&
        _state.project == null &&
        from == null &&
        until == null) {
      setState(() {
        _state
          ..found = null
          ..hasMore = false;
        _failed = _loading = false;
      });
      return;
    }
    final before = more ? _state.found?.firstOrNull?.sequence : null;
    final question = _question;
    setState(() => _loading = true);
    ManagementRoomPage? page;
    try {
      page = await widget.rooms.client.searchRoomMessages(
        text: _text,
        author: _state.author,
        projectId: _state.project,
        from: from,
        until: until,
        before: before,
      );
    } catch (_) {
      // Said below.
    }
    if (!mounted || request != _request) return;
    setState(() {
      _loading = false;
      _failed = page == null;
      if (page != null) {
        _state
          ..hasMore = page.hasMore
          ..asked = question
          ..found = [...page.messages, if (before != null) ...?_state.found];
      } else if (!more) {
        _state.found = null;
      }
    });
    if (!more && _results.hasClients) _results.jumpTo(0);
  }

  Future<void> _chooseTime(_Time time) async {
    if (time == _Time.dates) {
      final now = DateTime.now();
      final dates = await showDateRangePicker(
        context: context,
        firstDate: DateTime(2020),
        lastDate: now,
        initialDateRange: _state.dates,
      );
      if (dates == null || !mounted) return;
      _state.dates = dates;
    }
    _state.time = time;
    await _search();
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    final rooms = widget.rooms;
    final found = _state.found;
    final local = MaterialLocalizations.of(context);
    final agents = {
      for (final worker in rooms.knownWorkers)
        if (worker.agentType.isNotEmpty) worker.agentType,
    };
    final authors = <(String, ManagementRoomSearchAuthor?)>[
      (managementText(context, 'Anyone'), null),
      (
        managementText(context, 'You'),
        (kind: ManagementRoomAuthor.user, id: null, agentType: null),
      ),
      for (final bot in rooms.bots)
        if (!bot.archived)
          (
            bot.name,
            (kind: ManagementRoomAuthor.bot, id: bot.id, agentType: null),
          ),
      if (agents.isNotEmpty)
        (
          managementText(context, 'All Workers'),
          (kind: ManagementRoomAuthor.worker, id: null, agentType: null),
        ),
      for (final type in agents)
        (
          managementBotProviderName(type),
          (kind: ManagementRoomAuthor.worker, id: null, agentType: type),
        ),
    ];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ManagementRoomPanelHeader(
          title: 'Search Messages',
          onClose: widget.onClose,
        ),
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 12),
          child: CallbackShortcuts(
            bindings: {
              const SingleActivator(LogicalKeyboardKey.escape): widget.onClose,
            },
            child: TextField(
              key: const Key('management-room-search'),
              controller: _state.text,
              autofocus: !widget.touch || _state.found == null,
              textInputAction: TextInputAction.search,
              onChanged: _typed,
              onSubmitted: (_) => _search(),
              style: theme.textTheme.bodyMedium,
              decoration: InputDecoration(
                isDense: true,
                prefixIcon: const Icon(Icons.search, size: 16),
                prefixIconConstraints: const BoxConstraints(minWidth: 32),
                hintText: managementText(context, 'Words in a message'),
              ),
            ),
          ),
        ),
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 6),
          child: Wrap(
            children: [
              _filter<ManagementRoomSearchAuthor?>(
                'author',
                Icons.person_outline,
                authors,
                _state.author,
                (author) {
                  _state.author = author;
                  unawaited(_search());
                },
              ),
              ManagementProjectFilter(
                key: const ValueKey('management-room-search-project'),
                projects: [
                  for (final room in rooms.rooms)
                    (id: room.projectId, name: room.name, unread: 0),
                ],
                chosen: _state.project ?? '',
                touch: widget.touch,
                onChosen: (project) {
                  _state.project = project.isEmpty ? null : project;
                  unawaited(_search());
                },
                child: _button(
                  Icons.tag,
                  rooms.ofProject(_state.project)?.name ??
                      managementText(context, 'All Projects'),
                ),
              ),
              _filter<_Time>(
                'time',
                Icons.schedule,
                [
                  for (final time in _Time.values)
                    (managementText(context, time.label), time),
                ],
                _state.time,
                (time) => unawaited(_chooseTime(time)),
                shown: switch (_state.dates) {
                  final dates? when _state.time == _Time.dates =>
                    '${local.formatShortMonthDay(dates.start)} - ${local.formatShortMonthDay(dates.end)}',
                  _ => null,
                },
              ),
            ],
          ),
        ),
        Expanded(
          child: found == null || found.isEmpty
              ? Center(
                  child: Padding(
                    padding: const EdgeInsets.all(24),
                    child: ManagementText(
                      _loading
                          ? 'Loading…'
                          : _failed
                          ? 'The search did not work. Try again.'
                          : found == null
                          ? 'Write something or choose a filter.'
                          : 'Nothing was found.',
                      textAlign: TextAlign.center,
                      style: theme.textTheme.bodySmall,
                    ),
                  ),
                )
              : ListView.separated(
                  key: const Key('management-room-search-results'),
                  controller: _results,
                  padding: const EdgeInsets.fromLTRB(12, 4, 12, 12),
                  itemCount: found.length + (_state.hasMore || _failed ? 1 : 0),
                  separatorBuilder: (_, _) => const SizedBox(height: 4),
                  itemBuilder: (context, index) {
                    if (index == found.length) {
                      return Align(
                        child: _loading
                            ? ManagementText('Loading…', style: muted)
                            : TextButton(
                                key: const Key('management-room-search-more'),
                                onPressed: () => _search(more: true),
                                child: const ManagementText('Show Older'),
                              ),
                      );
                    }
                    // The newest comes first.
                    final message = found[found.length - 1 - index];
                    return ManagementRoomMessageLine(
                      key: ValueKey('management-found-${message.id}'),
                      message: message,
                      maxLines: 3,
                      projectName: rooms.ofProject(message.projectId)?.name,
                      onTap: () => widget.onOpen(message),
                    );
                  },
                ),
        ),
      ],
    );
  }

  Widget _filter<T>(
    String key,
    IconData icon,
    List<(String, T)> choices,
    T chosen,
    ValueChanged<T> onChosen, {
    String? shown,
  }) {
    final label =
        shown ??
        choices.where((choice) => choice.$2 == chosen).firstOrNull?.$1 ??
        choices.first.$1;
    // The value is wrapped, because a menu ignores a null choice.
    return PopupMenuButton<(T,)>(
      key: ValueKey('management-room-search-$key'),
      tooltip: '',
      onSelected: (choice) => onChosen(choice.$1),
      itemBuilder: (context) => [
        for (final (name, value) in choices)
          CheckedPopupMenuItem(
            value: (value,),
            checked: value == chosen,
            child: Text(name),
          ),
      ],
      child: _button(icon, label),
    );
  }

  Widget _button(IconData icon, String label) {
    final theme = Theme.of(context);
    return Padding(
      padding: EdgeInsets.symmetric(
        horizontal: 6,
        vertical: widget.touch ? 12 : 6,
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(icon, size: 14, color: theme.colorScheme.onSurfaceVariant),
          const SizedBox(width: 4),
          ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 140),
            child: Text(
              label,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.bodySmall,
            ),
          ),
        ],
      ),
    );
  }
}
