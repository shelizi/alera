import 'management_agent_client.dart';

/// A conversation the user had handed over to the lead of the group chat.
class ManagementRoomHandoff {
  const ManagementRoomHandoff({
    required this.chatId,
    required this.title,
    required this.summary,
    this.provider,
    this.botName,
    this.projectName,
    this.workspaceName,
    this.userWords = const [],
  });

  /// Null for anything else, so the text of the message is shown instead.
  static ManagementRoomHandoff? fromJson(Object? json) => switch (json) {
    {
      'managementSessionId': final String chat,
      'title': final String title,
      'summary': final String summary,
    } =>
      ManagementRoomHandoff(
        chatId: chat,
        title: title,
        summary: summary,
        provider: json['provider'] as String?,
        botName: json['botName'] as String?,
        projectName: json['projectName'] as String?,
        workspaceName: json['workspaceName'] as String?,
        userWords: [
          if (json['userWords'] case final List<Object?> words)
            ...words.whereType<String>(),
        ],
      ),
    _ => null,
  };

  final String chatId;
  final String title;

  /// What its Agent wrote. Nobody checked it.
  final String summary;
  final String? provider;
  final String? botName;
  final String? projectName;
  final String? workspaceName;

  /// What the user wrote there last, oldest first.
  final List<String> userWords;
}
