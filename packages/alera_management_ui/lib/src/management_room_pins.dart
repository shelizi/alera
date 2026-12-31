import 'package:alera_management/alera_management.dart';
import 'package:alera_shared/chat_card_words.dart';
import 'package:flutter/material.dart';

import 'management_close_question.dart';
import 'management_colors.dart';
import 'management_localizations.dart';
import 'management_room_message_line.dart';

/// The pinned messages above the others: one line until it is opened.
class ManagementRoomPins extends StatefulWidget {
  const ManagementRoomPins({
    super.key,
    required this.pins,
    required this.touch,
    required this.onOpen,
    required this.onUnpin,
  });

  /// The newest pin first, and never empty.
  final List<ManagementRoomMessage> pins;
  final bool touch;
  final ValueChanged<ManagementRoomMessage> onOpen;

  /// Null where nothing can be changed.
  final ValueChanged<ManagementRoomMessage>? onUnpin;

  @override
  State<ManagementRoomPins> createState() => _ManagementRoomPinsState();
}

class _ManagementRoomPinsState extends State<ManagementRoomPins> {
  bool _open = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final size = widget.touch ? 40.0 : 28.0;
    return DecoratedBox(
      decoration: BoxDecoration(
        border: Border(bottom: BorderSide(color: colors.outlineVariant)),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          Semantics(
            button: true,
            expanded: _open,
            child: InkWell(
              key: const Key('management-room-pins'),
              onTap: () => setState(() => _open = !_open),
              child: Padding(
                padding: EdgeInsets.symmetric(
                  horizontal: 12,
                  vertical: widget.touch ? 10 : 5,
                ),
                child: Row(
                  children: [
                    const Icon(
                      Icons.push_pin_outlined,
                      size: 14,
                      color: ManagementColors.link,
                    ),
                    const SizedBox(width: 6),
                    Expanded(
                      child: Text(
                        _open
                            ? managementText(context, 'Pinned Messages')
                            : managementHostWords(
                                context,
                                chatCardWords(widget.pins.first.text).trim(),
                              ).split('\n').first,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: theme.textTheme.bodySmall,
                      ),
                    ),
                    if (widget.pins.length > 1) ...[
                      const SizedBox(width: 6),
                      Text(
                        '${widget.pins.length}',
                        style: theme.textTheme.bodySmall?.copyWith(
                          color: colors.onSurfaceVariant,
                        ),
                      ),
                    ],
                    Icon(
                      _open ? Icons.expand_less : Icons.expand_more,
                      size: 16,
                      color: colors.onSurfaceVariant,
                    ),
                  ],
                ),
              ),
            ),
          ),
          if (_open)
            ConstrainedBox(
              constraints: const BoxConstraints(maxHeight: 200),
              child: ListView.separated(
                key: const Key('management-room-pins-list'),
                shrinkWrap: true,
                primary: false,
                padding: const EdgeInsets.fromLTRB(12, 0, 6, 6),
                itemCount: widget.pins.length,
                separatorBuilder: (_, _) => const SizedBox(height: 4),
                itemBuilder: (context, index) {
                  final pin = widget.pins[index];
                  return ManagementRoomMessageLine(
                    key: ValueKey('management-pin-${pin.id}'),
                    message: pin,
                    maxLines: 2,
                    onTap: () {
                      setState(() => _open = false);
                      widget.onOpen(pin);
                    },
                    trailing: widget.onUnpin == null
                        ? null
                        : IconButton(
                            tooltip: managementText(context, 'Unpin Message'),
                            iconSize: 14,
                            padding: EdgeInsets.zero,
                            constraints: BoxConstraints.tightFor(
                              width: size,
                              height: size,
                            ),
                            style: IconButton.styleFrom(
                              tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                            ),
                            onPressed: () => widget.onUnpin!(pin),
                            icon: const Icon(Icons.close),
                          ),
                  );
                },
              ),
            ),
        ],
      ),
    );
  }
}
