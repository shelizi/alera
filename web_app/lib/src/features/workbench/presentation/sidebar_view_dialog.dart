import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/sidebar_prefs.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:alera_web/src/features/workbench/presentation/sidebar_filter_section.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Chooses how the sidebar is grouped, ordered and filtered. Changes apply at
/// once, also in the other apps of this Host.
class const SidebarViewDialog({
  super.key,
  required final String runtimeId,
  required final bool supportsSections,
}) extends ConsumerWidget {
  static const _projectsHeight = 240.0;
  static const _tagsHeight = 160.0;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final prefs = ref.watch(sidebarPrefsProvider(runtimeId));
    final catalog = ref.watch(hostCatalogProvider(runtimeId)).value;
    final asList = ref.watch(
      workbenchLayoutControllerProvider.select((layout) => layout.agentsAsList),
    );
    void change(MobileViewPrefs Function(MobileViewPrefs prefs) change) =>
        unawaited(
          ref.read(sidebarPrefsProvider(runtimeId).notifier).change(change),
        );
    final groupBy = prefs.groupBy == .section && !supportsSections
        ? MobileWorkspaceGroupBy.project
        : prefs.groupBy;
    Widget workspaceSort(String label) => _SortRow(
      label: label,
      value: prefs.workspaceSort,
      allowManual: prefs.supportsManualOrder,
      onChanged: (sort) =>
          change((prefs) => prefs.copyWith(workspaceSort: sort)),
    );
    final projects = [...?catalog?.projects]
      ..sort((a, b) => a.name.toLowerCase().compareTo(b.name.toLowerCase()));
    return Dialog(
      backgroundColor: AleraTokens.surfaceElevated,
      insetPadding: const EdgeInsets.symmetric(
        horizontal: AleraTokens.space24,
        vertical: AleraTokens.space32,
      ),
      child: ConstrainedBox(
        constraints: const BoxConstraints(
          maxWidth: AleraWebTokens.viewOptionsWidth,
        ),
        child: Padding(
          padding: const EdgeInsets.fromLTRB(
            AleraTokens.space16,
            AleraTokens.space12,
            AleraTokens.space16,
            AleraTokens.space16,
          ),
          child: Column(
            mainAxisSize: .min,
            crossAxisAlignment: .stretch,
            children: [
              Row(
                children: [
                  Expanded(
                    child: Tr(
                      'View Options',
                      style: Theme.of(context).textTheme.titleSmall?.copyWith(
                        color: AleraTokens.foreground,
                        fontWeight: .w600,
                      ),
                    ),
                  ),
                  IconAction(
                    tooltip: 'Close',
                    icon: LucideIcons.x,
                    size: AleraWebTokens.iconButtonSize,
                    onPressed: () => Navigator.of(context).pop(),
                  ),
                ],
              ),
              const SizedBox(height: AleraTokens.space12),
              Flexible(
                child: SingleChildScrollView(
                  child: Column(
                    crossAxisAlignment: .stretch,
                    children: [
                      const ViewOptionLabel('Group By'),
                      const SizedBox(height: AleraTokens.space6),
                      _Segments<MobileWorkspaceGroupBy>(
                        value: groupBy,
                        choices: {
                          .none: 'None',
                          .project: 'Project',
                          if (supportsSections) .section: 'Section',
                        },
                        onChanged: (value) =>
                            change((prefs) => prefs.copyWith(groupBy: value)),
                      ),
                      const SizedBox(height: AleraTokens.space12),
                      switch (groupBy) {
                        .project => _SortRow(
                          label: 'Sort Projects By',
                          value: prefs.projectSort,
                          allowManual: prefs.supportsManualOrder,
                          onChanged: (sort) => change(
                            (prefs) => prefs.copyWith(projectSort: sort),
                          ),
                        ),
                        .section => _SortRow(
                          label: 'Sort Sections By',
                          value: prefs.sectionSort,
                          allowManual: false,
                          onChanged: (sort) => change(
                            (prefs) => prefs.copyWith(sectionSort: sort),
                          ),
                        ),
                        .none => workspaceSort('Sort Workspaces By'),
                      },
                      if (groupBy != .none) ...[
                        const SizedBox(height: AleraTokens.space8),
                        workspaceSort('Then Workspaces By'),
                      ],
                      const SizedBox(height: AleraTokens.space12),
                      const ViewOptionLabel('Show Workspaces'),
                      const SizedBox(height: AleraTokens.space6),
                      _Segments<MobileWorkspaceKindFilter>(
                        value: prefs.workspaceKindFilter,
                        choices: const {
                          .all: 'All',
                          .defaultOnly: 'Default',
                          .nonDefaultOnly: 'Non-Default',
                        },
                        onChanged: (value) => change(
                          (prefs) => prefs.copyWith(workspaceKindFilter: value),
                        ),
                      ),
                      const SizedBox(height: AleraTokens.space6),
                      _CheckRow(
                        label: 'Active Workspaces Only',
                        value: prefs.showActiveWorkspacesOnly,
                        onChanged: (value) => change(
                          (prefs) =>
                              prefs.copyWith(showActiveWorkspacesOnly: value),
                        ),
                      ),
                      _CheckRow(
                        label: 'Repeat Pinned Workspaces',
                        value: prefs.showPinnedWorkspacesBelow,
                        onChanged: (value) => change(
                          (prefs) =>
                              prefs.copyWith(showPinnedWorkspacesBelow: value),
                        ),
                      ),
                      _CheckRow(
                        label: 'Show Agents As List',
                        value: asList,
                        onChanged: ref
                            .read(workbenchLayoutControllerProvider.notifier)
                            .showAgentsAsList,
                      ),
                      const SizedBox(height: AleraTokens.space16),
                      const Divider(height: 1, color: AleraTokens.borderSubtle),
                      const SizedBox(height: AleraTokens.space12),
                      SidebarFilterSection(
                        title: 'Projects',
                        noun: 'project',
                        maxHeight: _projectsHeight,
                        leading: const AleraStatusDot(active: false),
                        options: [
                          for (final project in projects)
                            (id: project.id, name: project.name),
                        ],
                        selected: prefs.selectedProjectIds,
                        onChanged: (ids) => change(
                          (prefs) => prefs.copyWith(selectedProjectIds: ids),
                        ),
                      ),
                      const SizedBox(height: AleraTokens.space16),
                      const Divider(height: 1, color: AleraTokens.borderSubtle),
                      const SizedBox(height: AleraTokens.space12),
                      SidebarFilterSection(
                        title: 'Tags',
                        noun: 'tag',
                        maxHeight: _tagsHeight,
                        leading: const Icon(
                          LucideIcons.tag,
                          size: AleraTokens.iconSm,
                          color: AleraTokens.foregroundFaint,
                        ),
                        options: [
                          for (final tag
                              in catalog?.snapshot?.tags ??
                                  const <WorkspaceTagSummary>[])
                            (id: tag.id, name: tag.name),
                        ],
                        selected: prefs.selectedTagIds,
                        onChanged: (ids) => change(
                          (prefs) => prefs.copyWith(selectedTagIds: ids),
                        ),
                      ),
                    ],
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

class const _Segments<T extends Object>({
  super.key,
  required final T value,
  required final Map<T, String> choices,
  required final ValueChanged<T> onChanged,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => SegmentedButton<T>(
    showSelectedIcon: false,
    style: SegmentedButton.styleFrom(
      backgroundColor: AleraTokens.surface,
      foregroundColor: AleraTokens.foregroundMuted,
      selectedBackgroundColor: AleraTokens.accentSubtle,
      selectedForegroundColor: AleraTokens.foreground,
      side: const BorderSide(color: AleraTokens.borderSubtle),
      shape: RoundedRectangleBorder(
        borderRadius: .circular(AleraTokens.radiusMd),
      ),
      padding: const EdgeInsets.symmetric(
        horizontal: AleraTokens.space12,
        vertical: AleraTokens.space4,
      ),
      minimumSize: const Size(0, AleraWebTokens.iconButtonSize),
      tapTargetSize: .shrinkWrap,
      textStyle: Theme.of(context).textTheme.labelSmall,
    ),
    segments: [
      for (final MapEntry(key: choice, value: label) in choices.entries)
        ButtonSegment(value: choice, label: Tr(label)),
    ],
    selected: {value},
    onSelectionChanged: (selection) => onChanged(selection.single),
  );
}

class const _SortRow({
  required final String label,
  required final MobileWorkbenchSortBy value,
  required final bool allowManual,
  required final ValueChanged<MobileWorkbenchSortBy> onChanged,
}) extends StatelessWidget {
  static String _name(MobileWorkbenchSortBy sort) => switch (sort) {
    .name => 'Name',
    .recent => 'Recent',
    .activity => 'Agent Activity',
    .manual => 'Manual',
  };

  @override
  Widget build(BuildContext context) {
    final style = Theme.of(context).textTheme.bodySmall
        ?.copyWith(color: AleraTokens.foregroundMuted);
    return Row(
      children: [
        Expanded(child: Tr(label, style: style)),
        PopupMenuButton<MobileWorkbenchSortBy>(
          tooltip: context.tr(label),
          position: .under,
          initialValue: value,
          onSelected: onChanged,
          itemBuilder: (_) => [
            for (final sort in MobileWorkbenchSortBy.values)
              if (allowManual || sort != .manual)
                PopupMenuItem(
                  value: sort,
                  height: AleraWebTokens.menuRowHeight,
                  child: Row(
                    spacing: AleraTokens.space8,
                    children: [
                      Expanded(child: Tr(_name(sort))),
                      if (sort == value)
                        const Icon(
                          LucideIcons.check,
                          size: AleraTokens.space16,
                        ),
                    ],
                  ),
                ),
          ],
          child: Padding(
            padding: const EdgeInsets.symmetric(
              horizontal: AleraTokens.space8,
              vertical: AleraTokens.space4,
            ),
            child: Row(
              mainAxisSize: .min,
              spacing: AleraTokens.space4,
              children: [
                Tr(_name(value), style: style),
                const Icon(
                  LucideIcons.chevronDown,
                  size: AleraWebTokens.iconMd,
                  color: AleraTokens.foregroundFaint,
                ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}

class const _CheckRow({
  required final String label,
  required final bool value,
  required final ValueChanged<bool> onChanged,
}) extends StatelessWidget {
  static const _box = 18.0;

  @override
  Widget build(BuildContext context) => Align(
    alignment: .centerLeft,
    child: Semantics(
      checked: value,
      child: InkWell(
        onTap: () => onChanged(!value),
        borderRadius: .circular(AleraTokens.radiusSm),
        child: Padding(
          padding: const EdgeInsets.symmetric(
            horizontal: AleraTokens.space4,
            vertical: AleraTokens.space6,
          ),
          child: Row(
            mainAxisSize: .min,
            spacing: AleraTokens.space8,
            children: [
              AnimatedContainer(
                duration: AleraTokens.durationFast,
                width: _box,
                height: _box,
                decoration: BoxDecoration(
                  color: value
                      ? AleraTokens.accent
                      : AleraTokens.surfaceVariant,
                  borderRadius: .circular(AleraTokens.radiusSm),
                  border: .all(
                    color: value ? Colors.transparent : AleraTokens.border,
                  ),
                ),
                child: value
                    ? const Icon(
                        LucideIcons.check,
                        size: AleraWebTokens.iconMd,
                        color: AleraTokens.onAccent,
                      )
                    : null,
              ),
              Tr(label, style: Theme.of(context).textTheme.bodyMedium),
            ],
          ),
        ),
      ),
    ),
  );
}
