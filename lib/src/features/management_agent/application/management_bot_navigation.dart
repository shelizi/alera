import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:flutter/foundation.dart';

final class ManagementBotOpenRequest {
  const ManagementBotOpenRequest(this.host, this.sessionId, [this.label = '']);
  final RuntimeHostClient host;
  final String sessionId;
  final String label;
}

/// A view-only signal from the Bots section to the main work area. The Host and
/// exact session are carried together; changing Projects never alters either.
final class ManagementBotNavigation
    extends ValueNotifier<ManagementBotOpenRequest?> {
  ManagementBotNavigation({this.onChatsNamed, this.onChatsRemoved})
    : super(null);

  /// Reports what the open chats are called now.
  final ValueChanged<Map<String, String>>? onChatsNamed;

  /// The Bot or the chat was archived or removed on purpose.
  final ValueChanged<List<String>>? onChatsRemoved;

  void open(RuntimeHostClient host, String sessionId, [String label = '']) {
    value = ManagementBotOpenRequest(host, sessionId, label);
  }
}
