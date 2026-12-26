import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/sidebar_prefs.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Chooses how the sidebar is grouped, ordered and filtered. Changes apply at
/// once, also in the other apps of this Host.
class const SidebarViewDialog({
  super.key,
  required final String runtimeId,
  required final HostCatalog catalog,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final prefs = ref.watch(sidebarPrefsProvider(runtimeId));
    void change(MobileViewPrefs Function(MobileViewPrefs prefs) change) =>
        unawaited(
          ref.read(sidebarPrefsProvider(runtimeId).notifier).change(change),
        );
    Widget chips(String label, List<Widget> chips) => Column(
      crossAxisAlignment: .start,
      spacing: AleraTokens.space8,
      children: [
        Text(label, style: Theme.of(context).textTheme.labelMedium),
        Wrap(
          spacing: AleraTokens.space8,
          runSpacing: AleraTokens.space8,
          children: chips,
        ),
      ],
    );
    ChoiceChip choice<T>(
      String label,
      T value,
      T current,
      MobileViewPrefs Function(MobileViewPrefs prefs) apply,
    ) => ChoiceChip(
      label: Text(label),
      showCheckmark: false,
      selected: value == current,
      onSelected: (_) => change(apply),
    );
    FilterChip filter(
      String label, {
      required bool selected,
      required MobileViewPrefs Function(MobileViewPrefs prefs) apply,
    }) => FilterChip(
      label: Text(label),
      selected: selected,
      onSelected: (_) => change(apply),
    );
    final tags = catalog.snapshot?.tags ?? const <WorkspaceTagSummary>[];
    return AlertDialog(
      title: const Text('Group, Sort and Filter'),
      scrollable: true,
      content: SizedBox(
        width: AleraWebTokens.dialogWidth,
        child: Column(
          crossAxisAlignment: .start,
          mainAxisSize: .min,
          spacing: AleraTokens.space16,
          children: [
            chips('Group By', [
              for (final (label, value) in [
                ('Project', MobileWorkspaceGroupBy.project),
                if (catalog.snapshot?.sections.isNotEmpty ?? false)
                  ('Section', MobileWorkspaceGroupBy.section),
                ('Nothing', MobileWorkspaceGroupBy.none),
              ])
                choice(
                  label,
                  value,
                  prefs.groupBy,
                  (prefs) => prefs.copyWith(groupBy: value),
                ),
            ]),
            chips('Sort Projects By', [
              for (final sort in MobileWorkbenchSortBy.values)
                if (sort != .manual || prefs.supportsManualOrder)
                  choice(
                    sortLabel(sort),
                    sort,
                    prefs.projectSort,
                    (prefs) => prefs.copyWith(projectSort: sort),
                  ),
            ]),
            chips('Sort Workspaces By', [
              for (final sort in MobileWorkbenchSortBy.values)
                if (sort != .manual || prefs.supportsManualOrder)
                  choice(
                    sortLabel(sort),
                    sort,
                    prefs.workspaceSort,
                    (prefs) => prefs.copyWith(workspaceSort: sort),
                  ),
            ]),
            chips('Show', [
              for (final (label, value) in [
                ('All Workspaces', MobileWorkspaceKindFilter.all),
                ('Main Only', MobileWorkspaceKindFilter.defaultOnly),
                ('Worktrees Only', MobileWorkspaceKindFilter.nonDefaultOnly),
              ])
                choice(
                  label,
                  value,
                  prefs.workspaceKindFilter,
                  (prefs) => prefs.copyWith(workspaceKindFilter: value),
                ),
              filter(
                'Active Only',
                selected: prefs.showActiveWorkspacesOnly,
                apply: (prefs) => prefs.copyWith(
                  showActiveWorkspacesOnly: !prefs.showActiveWorkspacesOnly,
                ),
              ),
              filter(
                'Pinned Below Too',
                selected: prefs.showPinnedWorkspacesBelow,
                apply: (prefs) => prefs.copyWith(
                  showPinnedWorkspacesBelow: !prefs.showPinnedWorkspacesBelow,
                ),
              ),
            ]),
            if (catalog.projects.length > 1)
              chips('Only These Projects', [
                for (final project in catalog.projects)
                  filter(
                    project.name,
                    selected: prefs.selectedProjectIds.contains(project.id),
                    apply: (prefs) => prefs.copyWith(
                      selectedProjectIds: toggled(
                        prefs.selectedProjectIds,
                        project.id,
                      ),
                    ),
                  ),
              ]),
            if (tags.isNotEmpty)
              chips('Only These Tags', [
                for (final tag in tags)
                  filter(
                    tag.name,
                    selected: prefs.selectedTagIds.contains(tag.id),
                    apply: (prefs) => prefs.copyWith(
                      selectedTagIds: toggled(prefs.selectedTagIds, tag.id),
                    ),
                  ),
              ]),
          ],
        ),
      ),
      actions: [
        FilledButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Done'),
        ),
      ],
    );
  }
}

String sortLabel(MobileWorkbenchSortBy sort) => switch (sort) {
  .name => 'Name',
  .recent => 'Recently Used',
  .activity => 'Agent Activity',
  .manual => 'Manual Order',
};
