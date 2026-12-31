import 'package:alera_management/alera_management.dart';

/// Where choosing a conversation leads.
enum ManagementChatRoute {
  /// Another page shows it.
  otherPage,

  /// A page that shows only one conversation never takes another.
  ignored,

  /// It is shown elsewhere in this app.
  shownElsewhere,

  /// This panel shows it.
  here,
}

/// Which conversation the panel shows. [only] is set for a page that shows one
/// conversation, and [elsewhere] are those shown in other places.
class ManagementChatSelection {
  String? id;

  /// Whatever was read before it last went up is out of date.
  int get epoch => _epoch;
  int _epoch = 0;

  /// What to start with.
  void restore({
    required String? only,
    required String? remembered,
    required Set<String> elsewhere,
  }) {
    final wanted = only ?? remembered;
    id = elsewhere.contains(wanted) ? null : wanted;
  }

  /// [chosen] is false when only the list changed. [hasPages] is whether
  /// conversations can be opened on pages of their own.
  ManagementChatRoute route(
    String? wanted, {
    required bool chosen,
    required bool hasPages,
    required String? only,
    required Set<String> elsewhere,
  }) {
    if (hasPages && chosen && wanted != null && wanted != only) {
      return .otherPage;
    }
    if (only != null && wanted != only) return .ignored;
    if (wanted != null && elsewhere.contains(wanted)) return .shownElsewhere;
    return .here;
  }

  void show(String? wanted) {
    id = wanted;
    _epoch++;
  }

  /// Drops the reads that started before a change.
  void invalidate() => _epoch++;

  bool isCurrent(String wanted, int asked) => id == wanted && _epoch == asked;

  static String? first(List<ManagementJson> sessions, Set<String> elsewhere) =>
      sessions
          .map((row) => managementJson(row['record'])['id'])
          .whereType<String>()
          .where((id) => !elsewhere.contains(id))
          .firstOrNull;

  /// Whether the one conversation of such a page is not there any more.
  static bool gone(List<ManagementJson> sessions, String only) =>
      !sessions.any((row) => managementJson(row['record'])['id'] == only);
}
