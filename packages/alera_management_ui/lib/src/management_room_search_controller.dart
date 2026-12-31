import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_room_search_state.dart';
import 'management_rooms_controller.dart';

/// The requests of an open search: when to ask the Host, and which answer
/// still counts. What was found stays in [state].
class ManagementRoomSearchController extends ChangeNotifier {
  ManagementRoomSearchController(this.rooms, this.state);

  /// Of the chat the search is shown in now.
  ManagementRoomsController rooms;
  ManagementRoomSearchState state;

  /// The answer to a new question arrived, whoever asked it. It is read from
  /// its top.
  VoidCallback? onNewAnswer;

  bool failed = false;
  bool loading = false;

  /// The Host did not keep the choice between exact and fuzzy.
  bool fuzzyFailed = false;

  /// Only the answer to the last question counts.
  int _request = 0;
  Timer? _typing;
  bool _disposed = false;

  String get _text => state.text.text.trim();

  (DateTime?, DateTime?) get _range {
    final now = DateTime.now();
    DateTime back(int days) => DateTime(now.year, now.month, now.day - days);
    return switch (state.time) {
      ManagementRoomSearchTime.any => (null, null),
      ManagementRoomSearchTime.today => (back(0), null),
      ManagementRoomSearchTime.week => (back(6), null),
      ManagementRoomSearchTime.month => (back(29), null),
      // The last chosen day belongs to it.
      ManagementRoomSearchTime.dates => (
        state.dates?.start,
        switch (state.dates?.end) {
          final end? => DateTime(end.year, end.month, end.day + 1),
          null => null,
        },
      ),
    };
  }

  Object get _question =>
      (_text, state.author, state.project, _range.$1, _range.$2, state.fuzzy);

  /// Takes up what was looked for before.
  void open() {
    state.fuzzy ??= rooms.fuzzySearch;
    // Whoever comes back from a result goes on with the others.
    if (state.found == null || state.asked != _question) {
      unawaited(search());
    }
  }

  void typed() {
    _typing?.cancel();
    _typing = Timer(const Duration(milliseconds: 250), search);
    notifyListeners();
  }

  Future<void> search({bool more = false}) async {
    _typing?.cancel();
    final request = ++_request;
    final (from, until) = _range;
    // Without words there is nothing to misspell.
    final fuzzy = state.fuzzy == true && _text.isNotEmpty;
    if (_text.isEmpty &&
        state.author == null &&
        state.project == null &&
        from == null &&
        until == null) {
      state
        ..found = null
        ..hasMore = false
        ..searchLimited = false;
      failed = loading = false;
      notifyListeners();
      return;
    }
    final before = more && !fuzzy ? state.found?.firstOrNull?.sequence : null;
    final question = _question;
    loading = true;
    notifyListeners();
    ManagementRoomPage? page;
    try {
      page = await rooms.client.searchRoomMessages(
        text: _text,
        author: state.author,
        projectId: state.project,
        from: from,
        until: until,
        before: before,
        fuzzy: fuzzy,
        searchSnapshot: more && fuzzy ? state.searchSnapshot : null,
        searchOffset: more && fuzzy ? state.nextSearchOffset : null,
      );
    } catch (_) {
      // Said below.
    }
    if (_disposed || request != _request) return;
    loading = false;
    failed = page == null;
    if (page != null) {
      state
        ..hasMore = page.hasMore
        ..asked = question
        ..searchSnapshot = page.searchSnapshot
        ..nextSearchOffset = page.nextSearchOffset
        ..searchLimited = page.searchLimited
        ..found = [...page.messages, if (more) ...?state.found];
    } else if (!more) {
      state
        ..found = null
        ..hasMore = false
        ..searchLimited = false;
    }
    notifyListeners();
    if (!more) onNewAnswer?.call();
  }

  /// Searches again once the Host kept the choice.
  Future<void> setFuzzy(bool enabled) async {
    final previous = state.fuzzy == true;
    if (previous == enabled) return;
    fuzzyFailed = false;
    final (found, snapshot, offset) = (
      state.found,
      state.searchSnapshot,
      state.nextSearchOffset,
    );
    state
      ..fuzzy = enabled
      ..searchSnapshot = null
      ..nextSearchOffset = null;
    notifyListeners();
    try {
      await rooms.client.setRoomSearchFuzzy(enabled);
    } catch (_) {
      if (_disposed) return;
      state.fuzzy = previous;
      // What was found stays, so it goes on from where it was, unless an
      // answer changed it in the meantime.
      if (identical(found, state.found)) {
        state
          ..searchSnapshot = snapshot
          ..nextSearchOffset = offset;
      }
      fuzzyFailed = true;
      notifyListeners();
      return;
    }
    if (!_disposed) await search();
  }

  Future<void> setTime(ManagementRoomSearchTime time, {DateTimeRange? dates}) {
    if (dates != null) state.dates = dates;
    state.time = time;
    return search();
  }

  @override
  void dispose() {
    _disposed = true;
    _typing?.cancel();
    super.dispose();
  }
}
