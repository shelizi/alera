import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_dropdown_field.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_selection_order.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_view_prefs_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_view_prefs.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_manual_sidebar_order.dart';
import 'package:alera_mobile/src/features/workbench/presentation/manual_sidebar_order_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

Future<void> showWorkspaceViewOptionsSheet(
  BuildContext context,
  WidgetRef ref, {
  required String hostId,
  required WorkspaceListData data,
}) {
  return showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    builder: (_) => _WorkspaceViewOptions(hostId: hostId, data: data),
  );
}

class const _WorkspaceViewOptions({
  required final String hostId,
  required final WorkspaceListData data,
}) extends ConsumerWidget {
  List<AleraDropdownFieldEntry<MobileWorkbenchSortBy>> _entries(
    BuildContext context,
    MobileViewPrefs prefs,
    MobileWorkbenchSortBy selected, {
    bool section = false,
  }) => [
    AleraDropdownFieldEntry(value: .name, label: mobileText(context, 'Name')),
    AleraDropdownFieldEntry(
      value: .recent,
      label: mobileText(context, 'Recent'),
    ),
    AleraDropdownFieldEntry(
      value: .activity,
      label: mobileText(context, 'Agent Activity'),
    ),
    if ((!section && prefs.supportsManualOrder) || selected == .manual)
      AleraDropdownFieldEntry(
        value: .manual,
        label: mobileText(context, 'Manual'),
      ),
  ];

  Future<void> _editOrder(
    BuildContext context,
    WidgetRef ref,
    MobileViewPrefs prefs, {
    required bool projects,
  }) async {
    final controller = ref.read(
      mobileViewPrefsControllerProvider(hostId).notifier,
    );
    final positions = manualSidebarPositions(
      projects ? prefs.projectOrder : prefs.workspaceOrder,
    );
    final projectNames = {
      for (final project in data.projects) project.id: project.name,
    };
    final items =
        <ManualSidebarItem>[
          if (projects)
            for (final project in data.projects)
              (id: project.id, name: project.name, subtitle: project.repoPath)
          else
            for (final workspace in data.workspaces)
              if (!workspace.isArchived)
                (
                  id: workspace.id,
                  name: workspace.name,
                  subtitle:
                      '${projectNames[workspace.projectId] ?? workspace.projectId} · ${workspace.branch ?? workspace.path}',
                ),
        ]..sort(
          (a, b) =>
              compareManualSidebarItems(a.id, b.id, a.name, b.name, positions),
        );
    if (items.isEmpty) return;
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => ManualSidebarOrderScreen(
          title: mobileText(
            context,
            projects ? 'Project Order' : 'Workspace Order',
          ),
          items: items,
          onSave: (ids) => controller.saveManualOrder(
            projects: projects,
            observed: prefs,
            originalIds: items.map((item) => item.id).toList(),
            orderedIds: ids,
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final prefs = ref.watch(mobileViewPrefsControllerProvider(hostId)).value;
    if (prefs == null) {
      return const SafeArea(child: Center(child: CircularProgressIndicator()));
    }
    final controller = ref.read(
      mobileViewPrefsControllerProvider(hostId).notifier,
    );
    final groupByProject = prefs.groupBy == MobileWorkspaceGroupBy.project;
    final orderedProjects = sortProjectsForSelection(data.projects);
    return SafeArea(
      child: DraggableScrollableSheet(
        expand: false,
        initialChildSize: 0.78,
        builder: (context, scrollController) => ListView(
          controller: scrollController,
          padding: const EdgeInsets.all(AleraTokens.space16),
          children: <Widget>[
            MobileText(
              'View Options',
              style: Theme.of(context).textTheme.titleLarge,
            ),
            const SizedBox(height: AleraTokens.space12),
            AleraDropdownField<MobileWorkspaceGroupBy>(
              labelText: mobileText(context, 'Group By'),
              value:
                  !data.supportsSections &&
                      prefs.groupBy == MobileWorkspaceGroupBy.section
                  ? MobileWorkspaceGroupBy.project
                  : prefs.groupBy,
              entries: [
                AleraDropdownFieldEntry(
                  value: MobileWorkspaceGroupBy.none,
                  label: mobileText(context, 'None'),
                ),
                AleraDropdownFieldEntry(
                  value: MobileWorkspaceGroupBy.project,
                  label: mobileText(context, 'Project'),
                ),
                if (data.supportsSections)
                  AleraDropdownFieldEntry(
                    value: MobileWorkspaceGroupBy.section,
                    label: mobileText(context, 'Section'),
                  ),
              ],
              onChanged: controller.setGroupBy,
            ),
            const SizedBox(height: AleraTokens.space8),
            if (prefs.groupBy != MobileWorkspaceGroupBy.none) ...<Widget>[
              AleraDropdownField<MobileWorkbenchSortBy>(
                labelText: mobileText(
                  context,
                  groupByProject ? 'Sort Projects By' : 'Sort Sections By',
                ),
                value: groupByProject ? prefs.projectSort : prefs.sectionSort,
                onChanged: groupByProject
                    ? controller.setProjectSort
                    : controller.setSectionSort,
                entries: _entries(
                  context,
                  prefs,
                  groupByProject ? prefs.projectSort : prefs.sectionSort,
                  section: !groupByProject,
                ),
              ),
              if (groupByProject &&
                  prefs.supportsManualOrder &&
                  prefs.projectSort == .manual)
                OutlinedButton.icon(
                  onPressed: data.projects.isEmpty
                      ? null
                      : () => _editOrder(context, ref, prefs, projects: true),
                  icon: const Icon(Icons.reorder),
                  label: const MobileText('Edit Project Order'),
                ),
              const SizedBox(height: AleraTokens.space12),
              AleraDropdownField<MobileWorkbenchSortBy>(
                labelText: mobileText(context, 'Then Workspaces By'),
                value: prefs.workspaceSort,
                onChanged: controller.setWorkspaceSort,
                entries: _entries(context, prefs, prefs.workspaceSort),
              ),
            ] else
              AleraDropdownField<MobileWorkbenchSortBy>(
                labelText: mobileText(context, 'Sort Workspaces By'),
                value: prefs.workspaceSort,
                onChanged: controller.setWorkspaceSort,
                entries: _entries(context, prefs, prefs.workspaceSort),
              ),
            if (prefs.supportsManualOrder && prefs.workspaceSort == .manual)
              OutlinedButton.icon(
                onPressed:
                    data.workspaces.every((workspace) => workspace.isArchived)
                    ? null
                    : () => _editOrder(context, ref, prefs, projects: false),
                icon: const Icon(Icons.reorder),
                label: const MobileText('Edit Workspace Order'),
              ),
            const SizedBox(height: AleraTokens.space12),
            AleraDropdownField<MobileWorkspaceKindFilter>(
              labelText: mobileText(context, 'Show Workspaces'),
              value: prefs.workspaceKindFilter,
              onChanged: controller.setKindFilter,
              entries: <AleraDropdownFieldEntry<MobileWorkspaceKindFilter>>[
                AleraDropdownFieldEntry(
                  value: .all,
                  label: mobileText(context, 'All'),
                ),
                AleraDropdownFieldEntry(
                  value: .defaultOnly,
                  label: mobileText(context, 'Default Only'),
                ),
                AleraDropdownFieldEntry(
                  value: .nonDefaultOnly,
                  label: mobileText(context, 'Non-Default Only'),
                ),
              ],
            ),
            SwitchListTile(
              contentPadding: EdgeInsets.zero,
              title: const MobileText('Active Workspaces Only'),
              value: prefs.showActiveWorkspacesOnly,
              onChanged: controller.setShowActiveWorkspacesOnly,
            ),
            SwitchListTile(
              contentPadding: EdgeInsets.zero,
              title: const MobileText('Repeat Pinned Workspaces'),
              value: prefs.showPinnedWorkspacesBelow,
              onChanged: controller.setShowPinnedWorkspacesBelow,
            ),
            const SizedBox(height: AleraTokens.space16),
            const Divider(height: 1),
            const ListTile(
              contentPadding: EdgeInsets.zero,
              title: MobileText('Projects'),
            ),
            for (final project in orderedProjects)
              CheckboxListTile(
                contentPadding: EdgeInsets.zero,
                title: Text(project.name),
                value: prefs.selectedProjectIds.contains(project.id),
                onChanged: (_) => controller.setProjectFilter(
                  _toggle(prefs.selectedProjectIds, project.id),
                ),
              ),
            const Divider(height: 1),
            const ListTile(
              contentPadding: EdgeInsets.zero,
              title: MobileText('Tags'),
            ),
            for (final tag in data.tags)
              CheckboxListTile(
                contentPadding: EdgeInsets.zero,
                title: Text(tag.name),
                value: prefs.selectedTagIds.contains(tag.id),
                onChanged: (_) => controller.setTagFilter(
                  _toggle(prefs.selectedTagIds, tag.id),
                ),
              ),
          ],
        ),
      ),
    );
  }
}

Set<String> _toggle(Set<String> values, String value) {
  final next = <String>{...values};
  if (!next.remove(value)) next.add(value);
  return next;
}
