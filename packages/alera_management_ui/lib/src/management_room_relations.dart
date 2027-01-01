import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'management_close_question.dart';
import 'management_localizations.dart';
import 'management_markdown.dart';
import 'management_web_links.dart';
import 'management_room_board.dart';
import 'management_room_message_line.dart';
import 'management_rooms_controller.dart';

/// What led to a message and what came of it, in place of the messages.
class ManagementRoomRelations extends StatefulWidget {
  const ManagementRoomRelations({
    super.key,
    required this.rooms,
    required this.messageId,
    required this.touch,
    required this.onOpen,
    required this.onClose,
  });
  final ManagementRoomsController rooms;
  final String messageId;
  final bool touch;
  final ValueChanged<ManagementRoomMessage> onOpen;
  final VoidCallback onClose;

  @override
  State<ManagementRoomRelations> createState() =>
      _ManagementRoomRelationsState();
}

class _ManagementRoomRelationsState extends State<ManagementRoomRelations> {
  final _about = GlobalKey();
  List<ManagementRoomMessage>? _story;
  bool _failed = false;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  Future<void> _load() async {
    List<ManagementRoomMessage>? story;
    try {
      story = await widget.rooms.relations(widget.messageId);
    } catch (_) {
      // Said below.
    }
    if (!mounted) return;
    setState(() {
      _story = story;
      _failed = story == null;
    });
    // It may have a long story before it.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final about = _about.currentContext;
      if (about != null && about.mounted) {
        unawaited(Scrollable.ensureVisible(about, alignment: 0.2));
      }
    });
  }

  void _again() {
    setState(() => _failed = false);
    unawaited(_load());
  }

  /// How many answers lead from the beginning to each message.
  Map<String, int> _depths(List<ManagementRoomMessage> story) {
    final depths = <String, int>{};
    for (final message in story) {
      final before = depths[message.replyTo];
      depths[message.id] = before == null ? 0 : before + 1;
    }
    return depths;
  }

  @override
  Widget build(BuildContext context) => CallbackShortcuts(
    bindings: {
      const SingleActivator(LogicalKeyboardKey.escape): widget.onClose,
    },
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ManagementRoomPanelHeader(
          title: 'Related Messages',
          leads: widget.touch,
          onClose: widget.onClose,
        ),
        Expanded(child: _content(context)),
      ],
    ),
  );

  Widget _content(BuildContext context) {
    final story = _story;
    if (story == null) {
      return Center(
        child: Padding(
          padding: const EdgeInsets.all(24),
          child: _failed
              ? Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    ManagementText(
                      'The related messages could not be loaded. Try again.',
                      textAlign: TextAlign.center,
                      style: Theme.of(context).textTheme.bodySmall,
                    ),
                    const SizedBox(height: 8),
                    TextButton(
                      onPressed: _again,
                      child: const ManagementText('Try Again'),
                    ),
                  ],
                )
              : ManagementText(
                  'Loading…',
                  style: Theme.of(context).textTheme.bodySmall,
                ),
        ),
      );
    }
    final depths = _depths(story);
    // Deep stories stay readable on a phone.
    final (step, most) = widget.touch ? (12.0, 3) : (16.0, 4);
    return SingleChildScrollView(
      padding: const EdgeInsets.fromLTRB(12, 4, 12, 12),
      child: Align(
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 760),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: 8,
            children: [
              for (final message in story)
                Padding(
                  key: message.id == widget.messageId ? _about : null,
                  padding: EdgeInsets.only(
                    left: step * depths[message.id]!.clamp(0, most),
                  ),
                  child: ManagementRoomMessageLine(
                    key: ValueKey('management-related-${message.id}'),
                    message: message,
                    marked: message.id == widget.messageId,
                    onTap: () => widget.onOpen(message),
                    body: ManagementWebLinks.unlinked(
                      message.externalAgent,
                      ManagementMarkdown(
                        source:
                            managementCardChoiceWords(
                              context,
                              story,
                              message.id,
                              message.text,
                            ) ??
                            managementHostWords(context, message.text.trim()),
                        citations: message.citations,
                        files: message.fileLinks,
                        mouseOnly: widget.touch,
                      ),
                    ),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}
