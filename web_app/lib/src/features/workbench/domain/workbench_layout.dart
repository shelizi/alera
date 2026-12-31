import 'dart:math' as math;

import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/domain/diff_options.dart';

/// What covers the middle of the workbench. Only a phone leads to the quotas.
enum WorkbenchView { workspace, agents, chats, automations, quotas }

/// The tools beside the terminals.
enum WorkbenchPanel(final String label) {
  explorer('Explorer'),
  search('Search'),
  sourceControl('Source Control'),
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

  /// Whether the sidebar always lists the Agents instead of showing them as
  /// icons, and the workspaces whose list is open below the icons.
  final bool agentsAsList = false,
  final Set<String> expandedAgents = const {},
  final bool botsCollapsed = false,

  /// Quotas left out of the status bar.
  final Set<String> unpinnedQuotas = const {},

  /// How Source Control lists the changes.
  final bool changesAsTree = false,
  final bool changesByArea = true,

  /// The commits below them.
  final bool commitsOpen = false,
  final double commitsHeight = AleraWebTokens.commitsDefaultHeight,
  final DiffOptions diff = const DiffOptions(),
}) {
  static const _maxTabOrders = 50;

  factory fromJson(Map<String, Object?> json) => WorkbenchLayout(
    sidebarWidth: (json['sidebarWidth']! as num).toDouble(),
    sidebarCollapsed: json['sidebarCollapsed'] == true,
    panelWidth: (json['panelWidth']! as num).toDouble(),
    panelCollapsed: json['panelCollapsed'] == true,
    // The history was a panel of its own before.
    panel: json['panel'] == 'history'
        ? .sourceControl
        : WorkbenchPanel.values.byName(json['panel']! as String),
    tabOrders: {
      for (final MapEntry(:key, :value)
          in (json['tabOrders'] as Map<String, Object?>? ?? const {}).entries)
        key: (value! as List).cast<String>().toList(),
    },
    agentsAsList: json['agentsAsList'] == true,
    expandedAgents: {
      ...(json['expandedAgents'] as List? ?? const []).cast<String>(),
    },
    botsCollapsed: json['botsCollapsed'] == true,
    unpinnedQuotas: {
      ...(json['unpinnedQuotas'] as List? ?? const []).cast<String>(),
    },
    changesAsTree: json['changesAsTree'] == true,
    changesByArea: json['changesByArea'] != false,
    commitsOpen: json['commitsOpen'] == true || json['panel'] == 'history',
    commitsHeight:
        (json['commitsHeight'] as num?)?.toDouble() ??
        AleraWebTokens.commitsDefaultHeight,
    diff: switch (json['diff']) {
      final Map<String, Object?> diff => .fromJson(diff),
      _ => const .new(),
    },
  );

  Map<String, Object?> toJson() => {
    'sidebarWidth': sidebarWidth,
    'sidebarCollapsed': sidebarCollapsed,
    'panelWidth': panelWidth,
    'panelCollapsed': panelCollapsed,
    'panel': panel.name,
    if (tabOrders.isNotEmpty) 'tabOrders': tabOrders,
    if (agentsAsList) 'agentsAsList': true,
    if (expandedAgents.isNotEmpty) 'expandedAgents': [...expandedAgents],
    if (botsCollapsed) 'botsCollapsed': true,
    if (unpinnedQuotas.isNotEmpty) 'unpinnedQuotas': [...unpinnedQuotas],
    if (changesAsTree) 'changesAsTree': true,
    if (!changesByArea) 'changesByArea': false,
    if (commitsOpen) 'commitsOpen': true,
    'commitsHeight': commitsHeight,
    'diff': diff.toJson(),
  };

  WorkbenchLayout copyWith({
    double? sidebarWidth,
    bool? sidebarCollapsed,
    double? panelWidth,
    bool? panelCollapsed,
    WorkbenchPanel? panel,
    Map<String, List<String>>? tabOrders,
    bool? agentsAsList,
    Set<String>? expandedAgents,
    bool? botsCollapsed,
    Set<String>? unpinnedQuotas,
    bool? changesAsTree,
    bool? changesByArea,
    bool? commitsOpen,
    double? commitsHeight,
    DiffOptions? diff,
  }) => WorkbenchLayout(
    sidebarWidth: sidebarWidth ?? this.sidebarWidth,
    sidebarCollapsed: sidebarCollapsed ?? this.sidebarCollapsed,
    panelWidth: panelWidth ?? this.panelWidth,
    panelCollapsed: panelCollapsed ?? this.panelCollapsed,
    panel: panel ?? this.panel,
    tabOrders: tabOrders ?? this.tabOrders,
    agentsAsList: agentsAsList ?? this.agentsAsList,
    expandedAgents: expandedAgents ?? this.expandedAgents,
    botsCollapsed: botsCollapsed ?? this.botsCollapsed,
    unpinnedQuotas: unpinnedQuotas ?? this.unpinnedQuotas,
    changesAsTree: changesAsTree ?? this.changesAsTree,
    changesByArea: changesByArea ?? this.changesByArea,
    commitsOpen: commitsOpen ?? this.commitsOpen,
    commitsHeight: commitsHeight ?? this.commitsHeight,
    diff: diff ?? this.diff,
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
