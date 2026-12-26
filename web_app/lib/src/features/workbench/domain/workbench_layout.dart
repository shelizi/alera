import 'dart:math' as math;

import 'package:alera_web/src/app/theme/alera_web_tokens.dart';

/// What covers the middle of the workbench.
enum WorkbenchView { workspace, agents, groupChat, bots }

/// The tools beside the terminals.
enum WorkbenchPanel(final String label) {
  explorer('Explorer'),
  search('Search'),
  sourceControl('Source Control'),
  history('History'),
  pullRequests('Pull Requests'),
}

/// How the user arranged the window. Kept for the next visit.
class const WorkbenchLayout({
  final double sidebarWidth = AleraWebTokens.sidebarDefaultWidth,
  final bool sidebarCollapsed = false,
  final double panelWidth = AleraWebTokens.panelDefaultWidth,
  final bool panelCollapsed = false,
  final WorkbenchPanel panel = WorkbenchPanel.sourceControl,

  /// Tabs in the order the user gave them, by workspace, the last changed last.
  final Map<String, List<String>> tabOrders = const {},
}) {
  static const _maxTabOrders = 50;

  factory fromJson(Map<String, Object?> json) => WorkbenchLayout(
    sidebarWidth: (json['sidebarWidth']! as num).toDouble(),
    sidebarCollapsed: json['sidebarCollapsed'] == true,
    panelWidth: (json['panelWidth']! as num).toDouble(),
    panelCollapsed: json['panelCollapsed'] == true,
    panel: WorkbenchPanel.values.byName(json['panel']! as String),
    tabOrders: {
      for (final MapEntry(:key, :value)
          in (json['tabOrders'] as Map<String, Object?>? ?? const {}).entries)
        key: (value! as List).cast<String>().toList(),
    },
  );

  Map<String, Object?> toJson() => {
    'sidebarWidth': sidebarWidth,
    'sidebarCollapsed': sidebarCollapsed,
    'panelWidth': panelWidth,
    'panelCollapsed': panelCollapsed,
    'panel': panel.name,
    if (tabOrders.isNotEmpty) 'tabOrders': tabOrders,
  };

  WorkbenchLayout copyWith({
    double? sidebarWidth,
    bool? sidebarCollapsed,
    double? panelWidth,
    bool? panelCollapsed,
    WorkbenchPanel? panel,
    Map<String, List<String>>? tabOrders,
  }) => WorkbenchLayout(
    sidebarWidth: sidebarWidth ?? this.sidebarWidth,
    sidebarCollapsed: sidebarCollapsed ?? this.sidebarCollapsed,
    panelWidth: panelWidth ?? this.panelWidth,
    panelCollapsed: panelCollapsed ?? this.panelCollapsed,
    panel: panel ?? this.panel,
    tabOrders: tabOrders ?? this.tabOrders,
  );

  WorkbenchLayout withTabOrder(String workspace, List<String> order) {
    final orders = {...tabOrders}..remove(workspace);
    orders[workspace] = order;
    return copyWith(
      tabOrders: {
        for (final MapEntry(:key, :value) in orders.entries.skip(
          orders.length > _maxTabOrders ? orders.length - _maxTabOrders : 0,
        ))
          key: value,
      },
    );
  }

  /// The widths to draw in a window [width] wide. A side gives way before the
  /// terminals do, but what the user chose is kept for a larger window.
  ({double sidebar, double panel}) fit(double width) {
    final sidebar = sidebarCollapsed
        ? 0.0
        : sidebarWidth.clamp(
            AleraWebTokens.sidebarMinWidth,
            AleraWebTokens.sidebarMaxWidth,
          );
    if (panelCollapsed) return (sidebar: sidebar, panel: 0);
    final free =
        width -
        sidebar -
        AleraWebTokens.railWidth -
        AleraWebTokens.centerMinWidth;
    return (
      sidebar: sidebar,
      panel: panelWidth.clamp(
        AleraWebTokens.panelMinWidth,
        math.max(AleraWebTokens.panelMinWidth, free),
      ),
    );
  }
}

/// Keeps the layout in the browser.
abstract interface class WorkbenchLayoutStore {
  String? read();
  void write(String layout);
}
