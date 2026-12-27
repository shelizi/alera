import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/context_menu.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/presentation/add_project_dialog.dart';
import 'package:alera_web/src/features/workbench/presentation/workspace_commands.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// What the sidebar and the command palette do with projects.
class const ProjectCommands(final WorkspaceCommands workspaces) {
  MobileRuntimeClient get _client => workspaces.client;
  BuildContext get _context => workspaces.context;

  bool get canAdd => _client.supportsProjectManagement;

  void _refresh() =>
      workspaces.ref.invalidate(hostCatalogProvider(workspaces.runtimeId));

  Future<void> add() async {
    final workspaceId = await showDialog<String>(
      context: _context,
      builder: (_) => AddProjectDialog(client: _client),
    );
    if (workspaceId == null || !_context.mounted) return;
    _refresh();
    workspaces.onOpen(workspaceId);
  }

  Future<void> rename(ProjectSummary project) async {
    final name = await askName(
      _context,
      title: 'Rename Project',
      current: project.name,
    );
    if (name == null || !_context.mounted) return;
    await _change(() => _client.renameProject(project.id, name));
  }

  Future<void> remove(ProjectSummary project) async {
    try {
      if (_client.supportsPortableSettings &&
          !(await _client.loadPortableSettings()).confirmProjectRemoval) {
        return await _change(() => _client.removeProject(project.id));
      }
      final preview = await _client.previewProjectRemoval(project.id);
      if (!_context.mounted) return;
      final confirmed = await confirmAction(
        _context,
        title: _context.tr('Remove {project}?', {'project': project.name}),
        message: _context.tr(
          'Alera forgets this project with its {workspaces} workspaces and {tabs} tabs, and stops {terminals} running terminals. The files on the Host are kept.',
          {
            'workspaces': preview.workspaceCount,
            'tabs': preview.tabCount,
            'terminals': preview.activeSessionCount,
          },
        ),
        action: 'Remove',
      );
      if (!confirmed || !_context.mounted) return;
    } on Object catch (error) {
      if (_context.mounted) showError(_context, error);
      return;
    }
    await _change(() => _client.removeProject(project.id));
  }

  Future<void> _change(Future<void> Function() change) async {
    try {
      await change();
    } on Object catch (error) {
      if (_context.mounted) showError(_context, error);
    }
    if (_context.mounted) _refresh();
  }

  List<MenuEntry> menu(ProjectSummary project) => [
    if (canAdd)
      .new(
        label: 'Rename',
        icon: LucideIcons.pencil,
        onSelected: () => rename(project),
      ),
    if (workspaces.canChange)
      .new(
        label: 'New Workspace',
        icon: LucideIcons.plus,
        onSelected: project.supportsLinkedWorkspaces
            ? () => workspaces.create(project)
            : null,
      ),
    if (workspaces.canChange && _client.supportsWorkspaceSidebarParity)
      .new(
        label: 'Sleep Project',
        icon: LucideIcons.moon,
        onSelected: () => workspaces.sleepProject(project),
      ),
    if (canAdd) ...[
      MenuEntry.divider,
      .new(
        label: 'Remove Project',
        icon: LucideIcons.trash2,
        onSelected: () => remove(project),
      ),
    ],
  ];
}
