import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'management_bot_labels.dart';
import 'management_close_question.dart';
import 'management_localizations.dart';
import 'management_project_filter.dart';
import 'management_room_board.dart';
import 'management_room_message_line.dart';
import 'management_room_search_controller.dart';
import 'management_room_search_state.dart';
import 'management_rooms_controller.dart';

export 'management_room_search_state.dart';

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
  late final _search = ManagementRoomSearchController(widget.rooms, _state);

  ManagementRoomSearchState get _state => widget.state;

  @override
  void initState() {
    super.initState();
    _search
      ..addListener(() => setState(() {}))
      ..open();
  }

  @override
  void didUpdateWidget(ManagementRoomSearch old) {
    super.didUpdateWidget(old);
    _search
      ..rooms = widget.rooms
      ..state = _state;
  }

  @override
  void dispose() {
    _search.dispose();
    _results.dispose();
    super.dispose();
  }

  /// The answer to a new question is read from its top.
  Future<void> _show(Future<bool> answer) async {
    if (await answer && _results.hasClients) _results.jumpTo(0);
  }

  void _ask({bool more = false}) =>
      unawaited(_show(_search.search(more: more)));

  Future<void> _setFuzzy(bool enabled) async {
    if (await _search.setFuzzy(enabled)) await _show(_search.search());
  }

  Widget _matchedText(BuildContext context, ManagementRoomMessage message) {
    final shown = managementOwnAnswerSearch(
      context,
      message.text,
      message.searchMatches,
    );
    final text = shown.text.trim();
    final style = Theme.of(context).textTheme.bodyMedium;
    if (message.searchMatches.isEmpty || text.isEmpty) {
      return Text(
        managementHostWords(context, text),
        maxLines: 3,
        overflow: TextOverflow.ellipsis,
        style: style,
      );
    }
    final leading = shown.text.indexOf(text);
    final leadingRunes = shown.text.substring(0, leading).runes.length;
    final runes = text.runes.toList(growable: false);
    final spans = <TextSpan>[];
    var cursor = 0;
    for (final (start, end) in shown.matches) {
      // Two places inside one replaced word are the same place.
      final from = (start - leadingRunes).clamp(cursor, runes.length);
      final until = (end - leadingRunes).clamp(from, runes.length);
      if (from > cursor) {
        spans.add(
          TextSpan(text: String.fromCharCodes(runes.sublist(cursor, from))),
        );
      }
      if (until > from) {
        spans.add(
          TextSpan(
            text: String.fromCharCodes(runes.sublist(from, until)),
            style: TextStyle(
              backgroundColor: Theme.of(context).colorScheme.secondaryContainer,
              color: Theme.of(context).colorScheme.onSecondaryContainer,
            ),
          ),
        );
      }
      cursor = until;
    }
    if (cursor < runes.length) {
      spans.add(TextSpan(text: String.fromCharCodes(runes.sublist(cursor))));
    }
    return RichText(
      key: const Key('management-room-search-result-text'),
      maxLines: 3,
      overflow: TextOverflow.ellipsis,
      text: TextSpan(style: style, children: spans),
    );
  }

  Widget _more(TextStyle? muted) => _search.loading
      ? ManagementText('Loading…', style: muted)
      : TextButton(
          key: const Key('management-room-search-more'),
          onPressed: () => _ask(more: true),
          child: ManagementText(
            _state.unfinished ? 'Search Older Messages' : 'Show Older',
          ),
        );

  Future<void> _chooseTime(ManagementRoomSearchTime time) async {
    DateTimeRange? dates;
    if (time == ManagementRoomSearchTime.dates) {
      final now = DateTime.now();
      dates = await showDateRangePicker(
        context: context,
        firstDate: DateTime(2020),
        lastDate: now,
        initialDateRange: _state.dates,
      );
      if (dates == null || !mounted) return;
    }
    await _show(_search.setTime(time, dates: dates));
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
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.escape): widget.onClose,
      },
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          ManagementRoomPanelHeader(
            title: 'Search Messages',
            onClose: widget.onClose,
          ),
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 12),
            child: TextField(
              key: const Key('management-room-search'),
              controller: _state.text,
              focusNode: _state.focus,
              textInputAction: TextInputAction.search,
              onChanged: (_) => _search.typed(),
              onSubmitted: (_) => _ask(),
              style: theme.textTheme.bodyMedium,
              decoration: InputDecoration(
                isDense: true,
                prefixIcon: const Icon(Icons.search, size: 16),
                prefixIconConstraints: const BoxConstraints(minWidth: 32),
                hintText: managementText(context, 'Words in a message'),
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
                    _ask();
                  },
                ),
                ManagementProjectFilter(
                  key: const ValueKey('management-room-search-project'),
                  projects: [
                    for (final room in [...rooms.rooms, ...rooms.remoteRooms])
                      (id: room.projectId, name: room.name, unread: 0),
                  ],
                  chosen: _state.project ?? '',
                  touch: widget.touch,
                  onChosen: (project) {
                    _state.project = project.isEmpty ? null : project;
                    _ask();
                  },
                  child: _button(
                    Icons.tag,
                    rooms.ofProject(_state.project)?.name ??
                        managementText(context, 'All Projects'),
                  ),
                ),
                _filter<ManagementRoomSearchTime>(
                  'time',
                  Icons.schedule,
                  [
                    for (final time in ManagementRoomSearchTime.values)
                      (managementText(context, time.label), time),
                  ],
                  _state.time,
                  (time) => unawaited(_chooseTime(time)),
                  shown: switch (_state.dates) {
                    final dates?
                        when _state.time == ManagementRoomSearchTime.dates =>
                      '${local.formatShortMonthDay(dates.start)} - ${local.formatShortMonthDay(dates.end)}',
                    _ => null,
                  },
                ),
                if (rooms.offers('fuzzySearch'))
                  FilterChip(
                    key: const Key('management-room-search-fuzzy'),
                    selected: _state.fuzzy == true,
                    label: ManagementText('Fuzzy Search'),
                    onSelected: _setFuzzy,
                  ),
              ],
            ),
          ),
          if (_search.fuzzyFailed)
            Padding(
              key: const Key('management-room-search-fuzzy-failed'),
              padding: const EdgeInsets.symmetric(horizontal: 12),
              child: ManagementText(
                'The setting could not be changed. Try again.',
                style: muted?.copyWith(color: theme.colorScheme.error),
              ),
            ),
          if (_state.searchLimited)
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 12),
              child: ManagementText(
                _state.unfinished
                    ? 'Older messages have not been searched yet.'
                    : 'Search results are limited for speed. Refine your query to see older messages.',
                style: muted,
              ),
            ),
          Expanded(
            child: found == null || found.isEmpty
                ? Center(
                    // The filters can leave no room on a phone.
                    child: SingleChildScrollView(
                      padding: const EdgeInsets.all(24),
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          ManagementText(
                            _search.loading
                                ? 'Loading…'
                                : _search.failed
                                ? 'The search did not work. Try again.'
                                : found == null
                                ? 'Write something or choose a filter.'
                                : _state.unfinished
                                ? 'Nothing was found so far.'
                                : 'Nothing was found.',
                            textAlign: TextAlign.center,
                            style: theme.textTheme.bodySmall,
                          ),
                          if (found != null &&
                              _state.hasMore &&
                              !_search.loading)
                            _more(muted),
                        ],
                      ),
                    ),
                  )
                : ListView.separated(
                    key: const Key('management-room-search-results'),
                    controller: _results,
                    padding: const EdgeInsets.fromLTRB(12, 4, 12, 12),
                    itemCount:
                        found.length +
                        (_state.hasMore || _search.failed ? 1 : 0),
                    separatorBuilder: (_, _) => const SizedBox(height: 4),
                    itemBuilder: (context, index) {
                      if (index == found.length) {
                        return Align(child: _more(muted));
                      }
                      // The newest comes first.
                      final message = found[found.length - 1 - index];
                      return ManagementRoomMessageLine(
                        key: ValueKey('management-found-${message.id}'),
                        message: message,
                        maxLines: 3,
                        projectName: rooms.ofProject(message.projectId)?.name,
                        body: _matchedText(context, message),
                        onTap: () => widget.onOpen(message),
                      );
                    },
                  ),
          ),
        ],
      ),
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
