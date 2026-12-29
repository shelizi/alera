/// The Host lists what its group chat has to tell the user.
const mobileRoomNoticesCapability = 'mobileRoomNoticesV1';

enum RoomNoticeKind {
  done,
  failed,
  question,
  reply;

  static RoomNoticeKind? parse(Object? value) =>
      values.where((kind) => kind.name == value).firstOrNull;
}

/// One message of the group chat that the user wants to hear about.
class const RoomNotice({
  required final int sequence,
  required final RoomNoticeKind kind,
  required final String messageId,

  /// The same for all notices of one work, so a later one replaces it.
  required final String about,
  required final String authorName,
  required final String text,
  final String? title,
  final String? projectName,
  final DateTime? createdAt,

  /// It was read elsewhere, or nobody waits for the answer any more.
  final bool settled = false,
}) {
  /// Null for a kind that only a newer app knows.
  static RoomNotice? fromJson(Object? value) {
    if (value case {
      'sequence': final int sequence,
      'kind': final String name,
      'messageId': final String messageId,
      'about': final String about,
      'authorName': final String authorName,
      'text': final String text,
    }) {
      final kind = RoomNoticeKind.parse(name);
      if (kind == null) return null;
      return RoomNotice(
        sequence: sequence,
        kind: kind,
        messageId: messageId,
        about: about,
        authorName: authorName,
        text: text,
        title: value['title'] as String?,
        projectName: value['projectName'] as String?,
        createdAt: DateTime.tryParse('${value['createdAt']}'),
        settled: value['settled'] == true,
      );
    }
    throw const FormatException('Invalid room notice');
  }
}

class const RoomNoticePage({
  required final int latest,
  required final List<RoomNotice> items,

  /// How many came before [items].
  required final int earlier,
}) {
  factory fromJson(Object? value) {
    if (value case {
      'latest': final int latest,
      'items': final List<Object?> items,
      'earlier': final int earlier,
    }) {
      return RoomNoticePage(
        latest: latest,
        items: [for (final item in items) ?RoomNotice.fromJson(item)],
        earlier: earlier,
      );
    }
    throw const FormatException('Invalid room notices');
  }
}
