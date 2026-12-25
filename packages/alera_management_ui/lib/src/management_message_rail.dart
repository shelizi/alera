import 'package:flutter/material.dart';

typedef ManagementRailItem = ({String key, String text});

/// One mark per message of the person, to move through a long chat.
class ManagementMessageRail extends StatelessWidget {
  const ManagementMessageRail({
    super.key,
    required this.items,
    required this.current,
    required this.onJump,
  });
  final List<ManagementRailItem> items;
  final ValueNotifier<String?> current;
  final ValueChanged<String> onJump;

  /// Below this a chat is quicker to scroll than to aim at.
  static const minItems = 3;

  /// Room for the reading column and the rail beside it.
  static const minWidth = 560.0;

  /// From here on the rail stands beside the column without moving it.
  static const roomyWidth = 820.0;

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    return ValueListenableBuilder(
      valueListenable: current,
      builder: (context, key, _) => SizedBox(
        width: 28,
        child: ListView.builder(
          primary: false,
          reverse: true,
          shrinkWrap: true,
          itemExtent: 11,
          itemCount: items.length,
          itemBuilder: (context, index) {
            final item = items[items.length - 1 - index];
            final active = item.key == key;
            return Tooltip(
              message: item.text.length > 240
                  ? '${item.text.characters.take(240)}…'
                  : item.text,
              preferBelow: false,
              child: Semantics(
                button: true,
                label: item.text,
                child: InkWell(
                  canRequestFocus: false,
                  onTap: () => onJump(item.key),
                  child: Align(
                    alignment: Alignment.centerRight,
                    child: Container(
                      margin: const EdgeInsets.only(right: 6),
                      width: active ? 18 : 12,
                      height: 2,
                      decoration: BoxDecoration(
                        color: active ? colors.primary : colors.outline,
                        borderRadius: BorderRadius.circular(1),
                      ),
                    ),
                  ),
                ),
              ),
            );
          },
        ),
      ),
    );
  }
}
