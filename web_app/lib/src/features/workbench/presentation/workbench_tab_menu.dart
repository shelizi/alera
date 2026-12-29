import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/context_menu.dart';
import 'package:alera_web/src/features/workbench/domain/pane_layout.dart';
import 'package:alera_web/src/features/workbench/presentation/split_glyph.dart';
import 'package:alera_web/src/features/workbench/presentation/workbench_tab_chip.dart';
import 'package:flutter/foundation.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The context menu of a tab in the order of the desktop's. [group] are the
/// tabs of its pane.
List<MenuEntry> workbenchTabMenu({
  required WorkbenchTab tab,
  required List<WorkbenchTab> group,
  required MobileRuntimeClient client,

  /// False where only one pane fits on the screen.
  bool splits = true,

  /// Null when there is no room for another pane.
  required ValueChanged<PaneSide>? onSplit,
  required VoidCallback onKeep,
  required ValueChanged<WorkspaceTabSummary> onPin,
  required ValueChanged<WorkspaceTabSummary> onRename,
  required ValueChanged<WorkspaceTabSummary> onAutomaticTitle,
  required ValueChanged<String> onHistory,
  required ValueChanged<List<WorkbenchTab>> onClose,
}) {
  final index = group.indexWhere((other) => other.key == tab.key);
  final others = [
    for (final other in group)
      if (other.key != tab.key && !other.pinned) other,
  ];
  final right = [
    for (final other in group.skip(index + 1))
      if (!other.pinned) other,
  ];
  final terminal = tab.terminal;
  final document = tab.item.document;
  return [
    if (splits) ...[
      ...splitEntries(const [.up, .down, .left, .right], onSplit),
      MenuEntry.divider,
    ],
    if (tab.preview)
      .new(label: 'Keep Open', icon: LucideIcons.pin, onSelected: onKeep),
    if (terminal != null && client.supportsTabPin && terminal.canPin)
      .new(
        label: tab.pinned ? 'Unpin Tab' : 'Pin Tab',
        icon: LucideIcons.pin,
        onSelected: () => onPin(terminal),
      ),
    if (document != null &&
        document.isOneFile &&
        client.supportsWorkspaceGitFileHistory) ...[
      .new(
        label: 'View File History',
        icon: LucideIcons.gitGraph,
        onSelected: () => onHistory(document.path),
      ),
      MenuEntry.divider,
    ],
    .new(label: 'Close', icon: LucideIcons.x, onSelected: () => onClose([tab])),
    .new(
      label: 'Close Others',
      icon: LucideIcons.copyX,
      onSelected: others.isEmpty ? null : () => onClose(others),
    ),
    .new(
      label: 'Close Tabs to the Right',
      icon: LucideIcons.panelRightClose,
      onSelected: right.isEmpty ? null : () => onClose(right),
    ),
    if (terminal != null && client.supportsTabRename) ...[
      MenuEntry.divider,
      .new(
        label: 'Change Title',
        icon: LucideIcons.pencil,
        onSelected: () => onRename(terminal),
      ),
      if (client.supportsAutomaticTabTitle && terminal.isNamedByUser)
        .new(
          label: 'Use Automatic Title',
          icon: LucideIcons.refreshCw,
          onSelected: () => onAutomaticTitle(terminal),
        ),
    ],
  ];
}
