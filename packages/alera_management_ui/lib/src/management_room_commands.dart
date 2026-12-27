import 'package:flutter/widgets.dart';

import 'management_rooms_controller.dart';
import 'management_suggestions.dart';

/// Offers the commands of the Bot that gets the message, once it starts with
/// a `/`.
class ManagementRoomCommands {
  ManagementRoomCommands(this.suggestions, this._changed);
  final ManagementSuggestionModel suggestions;

  /// The commands arrived.
  final VoidCallback _changed;
  String? _bot;
  List<ManagementCommand> _commands = const [];

  /// [bot] is null when the message goes to a worker, a new Agent or nobody.
  void update(
    ManagementRoomsController rooms,
    TextEditingValue draft,
    String? bot,
  ) {
    final wanted = draft.text.startsWith('/') && rooms.offers('commands')
        ? bot
        : null;
    if (wanted != _bot) {
      _bot = wanted;
      _commands = const [];
      if (wanted != null) _load(rooms, wanted);
    }
    suggestions.update(draft, _commands, null);
  }

  Future<void> _load(ManagementRoomsController rooms, String bot) async {
    try {
      final commands = await rooms.commands(bot);
      if (bot != _bot) return;
      _commands = commands;
      _changed();
    } catch (_) {
      // The command can still be typed.
    }
  }

  void dispose() {
    _bot = null;
    suggestions.dispose();
  }
}
