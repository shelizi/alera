import 'package:alera_mobile/src/core/json_payload_fields.dart';

enum MobileWorkspaceGroupBy { none, project, section }

enum MobileWorkbenchSortBy { name, recent, activity, manual }

enum MobileWorkspaceKindFilter { all, defaultOnly, nonDefaultOnly }

/// Runtime-shared sidebar state mirroring the desktop `WorkbenchViewPrefs`
/// fields that also apply on a small screen.
class const MobileViewPrefs({
  final MobileWorkbenchSortBy sectionSort = MobileWorkbenchSortBy.name,
  final Set<String> collapsedSectionIds = const <String>{},
  final bool othersSectionCollapsed = false,
  final MobileWorkspaceGroupBy groupBy = MobileWorkspaceGroupBy.project,
  final bool pinnedSectionCollapsed = false,
  final bool allSectionCollapsed = false,
  final bool showPinnedWorkspacesBelow = true,
  final MobileWorkbenchSortBy projectSort = MobileWorkbenchSortBy.name,
  final MobileWorkbenchSortBy workspaceSort = MobileWorkbenchSortBy.name,
  final List<String> projectOrder = const <String>[],
  final List<String> workspaceOrder = const <String>[],
  final bool supportsManualOrder = false,
  final MobileWorkspaceKindFilter workspaceKindFilter =
      MobileWorkspaceKindFilter.all,
  final bool showActiveWorkspacesOnly = false,
  final Set<String> selectedProjectIds = const <String>{},
  final Set<String> selectedTagIds = const <String>{},
  final Set<String> collapsedProjectIds = const <String>{},
  final Set<String> collapsedParentWorkspaceIds = const <String>{},
  final int revision = 0,
  final bool desktopInitialized = false,
}) {
  MobileViewPrefs copyWith({
    MobileWorkspaceGroupBy? groupBy,
    bool? pinnedSectionCollapsed,
    bool? allSectionCollapsed,
    bool? showPinnedWorkspacesBelow,
    MobileWorkbenchSortBy? sectionSort,
    Set<String>? collapsedSectionIds,
    bool? othersSectionCollapsed,
    MobileWorkbenchSortBy? projectSort,
    MobileWorkbenchSortBy? workspaceSort,
    List<String>? projectOrder,
    List<String>? workspaceOrder,
    bool? supportsManualOrder,
    MobileWorkspaceKindFilter? workspaceKindFilter,
    bool? showActiveWorkspacesOnly,
    Set<String>? selectedProjectIds,
    Set<String>? selectedTagIds,
    Set<String>? collapsedProjectIds,
    Set<String>? collapsedParentWorkspaceIds,
    int? revision,
    bool? desktopInitialized,
  }) {
    return MobileViewPrefs(
      groupBy: groupBy ?? this.groupBy,
      pinnedSectionCollapsed:
          pinnedSectionCollapsed ?? this.pinnedSectionCollapsed,
      allSectionCollapsed: allSectionCollapsed ?? this.allSectionCollapsed,
      showPinnedWorkspacesBelow:
          showPinnedWorkspacesBelow ?? this.showPinnedWorkspacesBelow,
      sectionSort: sectionSort ?? this.sectionSort,
      collapsedSectionIds: collapsedSectionIds ?? this.collapsedSectionIds,
      othersSectionCollapsed:
          othersSectionCollapsed ?? this.othersSectionCollapsed,
      projectSort: projectSort ?? this.projectSort,
      workspaceSort: workspaceSort ?? this.workspaceSort,
      projectOrder: projectOrder ?? this.projectOrder,
      workspaceOrder: workspaceOrder ?? this.workspaceOrder,
      supportsManualOrder: supportsManualOrder ?? this.supportsManualOrder,
      workspaceKindFilter: workspaceKindFilter ?? this.workspaceKindFilter,
      showActiveWorkspacesOnly:
          showActiveWorkspacesOnly ?? this.showActiveWorkspacesOnly,
      selectedProjectIds: selectedProjectIds ?? this.selectedProjectIds,
      selectedTagIds: selectedTagIds ?? this.selectedTagIds,
      collapsedProjectIds: collapsedProjectIds ?? this.collapsedProjectIds,
      collapsedParentWorkspaceIds:
          collapsedParentWorkspaceIds ?? this.collapsedParentWorkspaceIds,
      revision: revision ?? this.revision,
      desktopInitialized: desktopInitialized ?? this.desktopInitialized,
    );
  }

  factory fromJson(Map<String, Object?> json) {
    final projectOrder = _orderedIds(json['projectOrder']);
    final workspaceOrder = _orderedIds(json['workspaceOrder']);
    return MobileViewPrefs(
      groupBy:
          MobileWorkspaceGroupBy.values
              .where((value) => value.name == json['groupBy'])
              .firstOrNull ??
          MobileWorkspaceGroupBy.project,
      sectionSort:
          MobileWorkbenchSortBy.values
              .where((value) => value.name == json['sectionSort'])
              .firstOrNull ??
          MobileWorkbenchSortBy.name,
      collapsedSectionIds: json.stringList('collapsedSectionIds').toSet(),
      othersSectionCollapsed: json['othersSectionCollapsed'] == true,
      pinnedSectionCollapsed: json['pinnedSectionCollapsed'] == true,
      allSectionCollapsed: json['allSectionCollapsed'] == true,
      showPinnedWorkspacesBelow:
          json['showPinnedWorkspacesBelow'] as bool? ?? true,
      projectSort: _sortBy(json['projectSort']),
      workspaceSort: _sortBy(json['workspaceSort']),
      projectOrder: projectOrder ?? const [],
      workspaceOrder: workspaceOrder ?? const [],
      supportsManualOrder: projectOrder != null && workspaceOrder != null,
      workspaceKindFilter:
          MobileWorkspaceKindFilter.values
              .where((value) => value.name == json['workspaceKindFilter'])
              .firstOrNull ??
          MobileWorkspaceKindFilter.all,
      showActiveWorkspacesOnly: json['showActiveWorkspacesOnly'] == true,
      selectedProjectIds: json.stringList('selectedProjectIds').toSet(),
      selectedTagIds: json.stringList('selectedTagIds').toSet(),
      collapsedProjectIds: json.stringList('collapsedProjectIds').toSet(),
      collapsedParentWorkspaceIds: json
          .stringList('collapsedParentWorkspaceIds')
          .toSet(),
    );
  }

  factory fromRecordJson(Map<String, Object?> json) {
    return MobileViewPrefs.fromJson(json.mapValue('prefs')).copyWith(
      revision: (json['revision'] as num?)?.toInt() ?? 0,
      desktopInitialized: json['desktopInitialized'] == true,
    );
  }

  static MobileWorkbenchSortBy _sortBy(Object? raw) =>
      MobileWorkbenchSortBy.values
          .where((value) => value.name == raw)
          .firstOrNull ??
      MobileWorkbenchSortBy.name;

  static List<String>? _orderedIds(Object? raw) {
    if (raw is! List ||
        raw.any((value) => value is! String || value.trim().isEmpty)) {
      return null;
    }
    final ids = raw.cast<String>();
    if (ids.toSet().length != ids.length) return null;
    return List.unmodifiable(ids);
  }

  Map<String, Object?> toJson() {
    return <String, Object?>{
      'groupBy': groupBy.name,
      'pinnedSectionCollapsed': pinnedSectionCollapsed,
      'allSectionCollapsed': allSectionCollapsed,
      'showPinnedWorkspacesBelow': showPinnedWorkspacesBelow,
      'sectionSort': sectionSort.name,
      'collapsedSectionIds': collapsedSectionIds.toList(),
      'othersSectionCollapsed': othersSectionCollapsed,
      'projectSort': projectSort.name,
      'workspaceSort': workspaceSort.name,
      if (supportsManualOrder) 'projectOrder': projectOrder,
      if (supportsManualOrder) 'workspaceOrder': workspaceOrder,
      'workspaceKindFilter': workspaceKindFilter.name,
      'showActiveWorkspacesOnly': showActiveWorkspacesOnly,
      'selectedProjectIds': selectedProjectIds.toList(),
      'selectedTagIds': selectedTagIds.toList(),
      'collapsedProjectIds': collapsedProjectIds.toList(),
      'collapsedParentWorkspaceIds': collapsedParentWorkspaceIds.toList(),
    };
  }
}
