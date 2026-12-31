import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

/// What was looked for, kept while the group chat is open.
class ManagementRoomSearchState {
  final text = TextEditingController();
  final focus = FocusNode(debugLabel: 'management-room-search');
  ManagementRoomSearchAuthor? author;

  /// Null for all projects.
  String? project;
  ManagementRoomSearchTime time = ManagementRoomSearchTime.any;
  DateTimeRange? dates;

  /// What was found, for which question, and how far it was read.
  List<ManagementRoomMessage>? found;
  bool hasMore = false;
  bool? fuzzy;
  int? searchSnapshot;
  int? nextSearchOffset;
  bool searchLimited = false;
  Object? asked;
  double offset = 0;

  /// The Host did not get to the older messages yet, but goes on when asked.
  bool get unfinished => searchLimited && hasMore;

  void focusAndSelectAll() {
    focus.requestFocus();
    text.selection = TextSelection(
      baseOffset: 0,
      extentOffset: text.text.length,
    );
  }

  void dispose() {
    focus.dispose();
    text.dispose();
  }
}

enum ManagementRoomSearchTime {
  any('Any Time'),
  today('Today'),
  week('Last 7 Days'),
  month('Last 30 Days'),
  dates('Choose Dates…');

  ManagementRoomSearchTime(this.label);
  final String label;
}
