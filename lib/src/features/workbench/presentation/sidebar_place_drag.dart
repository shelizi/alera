import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/features/workbench/presentation/terminal_path_drop.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';

/// Something of the sidebar that the group chat can be told about. Reordering
/// has its own data, so neither takes the other.
abstract interface class SidebarPlaceDrag {
  ManagementRoomPlace get place;
}

/// A Project, or an Agent in its Terminal. Nothing else takes them.
class const SidebarPlaceDragData({required this.place})
    implements SidebarPlaceDrag {
  @override
  final ManagementRoomPlace place;
}

/// A worktree is also a folder for a Terminal and for the chat of a Bot.
class const SidebarWorktreeDragData({required super.paths, required this.place})
    extends TerminalPathDragData
    implements SidebarPlaceDrag {
  @override
  final ManagementRoomPlace place;
}

/// What follows the pointer.
class const SidebarDragLabel({super.key, required final String label})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Material(
    color: AleraTokens.surfaceElevated,
    borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
    child: Padding(
      padding: const EdgeInsets.all(AleraTokens.space8),
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 240),
        child: Text(label, maxLines: 1, overflow: .ellipsis),
      ),
    ),
  );
}
