import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/widgets.dart';

import 'management_lead_settings.dart';
import 'management_localizations.dart';

/// Gives the group chat its lead when the app starts, so nobody has to open
/// the chat for it. The Host chooses the Agent, and makes only one lead even
/// when two apps ask at once.
class ManagementLeadStarter {
  ManagementLeadStarter(this._client, {this.locale});
  final ManagementAgentClient _client;
  final Locale? locale;
  Timer? _again;
  int _looks = 0;
  bool _disposed = false;

  Future<void> look() async {
    _again?.cancel();
    if (await _settled() || _disposed) return;
    // No Agent may be installed yet, or the Host is away. That is no error.
    _again = Timer(
      _looks++ < 4 ? const Duration(seconds: 15) : const Duration(minutes: 1),
      () => unawaited(look()),
    );
  }

  /// Once there is a lead it stays, also when somebody archives it.
  Future<bool> _settled() async {
    try {
      final (_, room) = await _client.rooms();
      if (_disposed || room?.lead != null) return true;
      // An older Host gets its lead when the chat is opened.
      if (room == null || !room.features.contains('ensureLead')) return false;
      final locale =
          this.locale ?? WidgetsBinding.instance.platformDispatcher.locale;
      return await _client.ensureRoomLead(
            name: managementTranslate(locale, 'Lead'),
            instructions: managementTranslate(
              locale,
              managementLeadInstructions,
            ),
          ) !=
          null;
    } catch (_) {
      return false;
    }
  }

  void dispose() {
    _disposed = true;
    _again?.cancel();
  }
}
