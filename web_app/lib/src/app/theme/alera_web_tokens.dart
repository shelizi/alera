/// Sizes of the desktop workbench that a phone has no use for. The values are
/// those of the desktop's `AleraTokens`, so both look the same side by side.
abstract final class AleraWebTokens {
  /// Shared by every band along the top, so their dividers line up.
  static const double headerHeight = 44;
  static const double statusBarHeight = 30;
  static const double railWidth = 52;
  static const double sidebarMinWidth = 220;
  static const double sidebarDefaultWidth = 300;
  static const double sidebarMaxWidth = 460;
  static const double panelMinWidth = 220;
  static const double panelDefaultWidth = 320;

  static const double commitsMinHeight = 96;
  static const double commitsDefaultHeight = 256;
  static const double commitsMaxHeight = 520;

  /// What resizing a side panel leaves for the terminals.
  static const double centerMinWidth = 360;

  static const double contextMenuWidth = 220;
  static const double menuRowHeight = 32;
  static const double paletteWidth = 560;
  static const double paletteHeight = 420;
  static const double dialogWidth = 440;
  static const double viewOptionsWidth = 460;
  static const double tooltipMaxWidth = 480;
  static const double denseFieldHeight = 40;
  static const double iconButtonSize = 30;
  static const double stripButtonSize = 28;
  static const double iconMd = 14;
  static const double strokeThin = 1.5;
  static const double resizeHandleWidth = 5;
  static const double scrollbarThickness = 4;
}
