import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:flutter/foundation.dart';

final class ManagementBotOpenRequest {
  const ManagementBotOpenRequest(this.host, this.sessionId);
  final RuntimeHostClient host;
  final String sessionId;
}

/// A view-only signal to the existing Management Agent dock. The Host and
/// exact session are carried together; changing Projects never alters either.
final class ManagementBotNavigation
    extends ValueNotifier<ManagementBotOpenRequest?> {
  ManagementBotNavigation() : super(null);

  void open(RuntimeHostClient host, String sessionId) {
    value = ManagementBotOpenRequest(host, sessionId);
  }
}
