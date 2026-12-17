import 'dart:async';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_rename_dialog.dart';
import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/features/projects/application/project_sleep_batch.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/projects/application/projects_controller.dart';
import 'package:alera_mobile/src/features/projects/domain/project_management_models.dart';
import 'package:alera_mobile/src/features/projects/presentation/project_creation_dialogs.dart';
import 'package:alera_mobile/src/features/projects/presentation/project_setup_screen.dart';
import 'package:alera_mobile/src/features/projects/presentation/remote_directory_picker_screen.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/settings/application/host_settings_controller.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/host_section_activity.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_list_visit_cache.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_list_visit_view.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

enum _ProjectAction { rename, setup, sleep, remove }

class const ProjectsScreen({super.key, required final PairedHostProfile host})
    extends ConsumerStatefulWidget {
  @override
  ConsumerState<ProjectsScreen> createState() => _ProjectsScreenState();
}

class _ProjectsScreenState extends ConsumerState<ProjectsScreen> {
  static final _logger = Logger('ProjectsScreen');
  final _query = TextEditingController();
  final _selected = <String>{};
  bool _selecting = false;
  bool _busy = false;
  String? _progress;
  PairedHostProfile get host => widget.host;

  @override
  void dispose() {
    _query.dispose();
    super.dispose();
  }

  void _leaveSelection() {
    if (_busy) return;
    setState(() {
      _selecting = false;
      _selected.clear();
    });
  }

  void _toggleProject(String id) {
    if (_busy) return;
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() {
      _selecting = true;
      if (!_selected.add(id)) _selected.remove(id);
    });
  }

  Future<void> _sleepProjects(List<ProjectSummary> projects) async {
    if (_busy || projects.isEmpty) return;
    final ids = projects.map((project) => project.id).toSet();
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() {
      _busy = true;
      _progress = mobileText(context, 'Reviewing workspace membership…');
    });
    try {
      final client = await ref.read(workspaceClientProvider(host.id).future);
      final plan = await previewProjectSleep(client, ids);
      if (!mounted || !HostSectionActivity.canNavigate(context)) return;
      if (plan.targets.isEmpty) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(content: MobileText('No active workspaces to sleep.')),
        );
        return;
      }
      // The confirmation is interactive, not an in-flight RPC.
      setState(() => _progress = null);
      final confirmed = await showDialog<bool>(
        context: context,
        builder: (dialogContext) => AlertDialog(
          title: Text(
            projects.length == 1
                ? mobileText(dialogContext, 'Sleep this project?')
                : mobileText(dialogContext, 'Sleep {count} projects?', {
                    'count': projects.length,
                  }),
          ),
          content: SingleChildScrollView(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  mobileText(
                    dialogContext,
                    'Close all tabs and terminals in {count} active workspaces. Files, branches and worktrees are preserved. Unsaved desktop editor changes may be lost.',
                    {'count': plan.targets.length},
                  ),
                ),
                const SizedBox(height: 12),
                for (final project in projects)
                  Padding(
                    padding: const EdgeInsets.only(bottom: 4),
                    child: Text(
                      mobileText(dialogContext, '{name} · {count} workspaces', {
                        'name': project.name,
                        'count': plan.targets
                            .where(
                              (workspace) => workspace.projectId == project.id,
                            )
                            .length,
                      }),
                    ),
                  ),
              ],
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(dialogContext, false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(dialogContext, true),
              child: const MobileText('Sleep All'),
            ),
          ],
        ),
      );
      if (!mounted || confirmed != true) return;
      setState(
        () => _progress = mobileText(
          context,
          'Sleeping {completed} / {total}',
          {'completed': 0, 'total': plan.targets.length},
        ),
      );
      final result = await executeProjectSleep(
        client,
        plan,
        onProgress: (completed, total) {
          if (mounted) {
            setState(
              () => _progress = mobileText(
                context,
                'Sleeping {completed} / {total}',
                {'completed': completed, 'total': total},
              ),
            );
          }
        },
      );
      if (!mounted) return;
      final message = result.unconfirmedWorkspace == null
          ? mobileText(context, '{count} workspaces slept', {
              'count': result.confirmed,
            })
          : mobileText(
              context,
              '{confirmed} / {total} confirmed. Stopped at {workspace}; refresh before retrying.',
              {
                'confirmed': result.confirmed,
                'total': result.total,
                'workspace': result.unconfirmedWorkspace!,
              },
            );
      ScaffoldMessenger.of(context)
          .showSnackBar(SnackBar(content: Text(message)));
      if (result.unconfirmedWorkspace == null) {
        setState(() {
          _selected.clear();
          _selecting = false;
        });
      }
    } on Object catch (error) {
      if (mounted) _showError(context, error);
    } finally {
      if (mounted) {
        ref.invalidate(workspaceListControllerProvider(host.id));
        setState(() {
          _busy = false;
          _progress = null;
        });
      }
    }
  }

  Future<void> _openProject(ProjectSummary project) async {
    if (_busy) return;
    try {
      final client = await ref.read(workspaceClientProvider(host.id).future);
      final workspaces = await client.listWorkspaces();
      final main = workspaces
          .where(
            (workspace) =>
                workspace.projectId == project.id &&
                workspace.isMain &&
                workspace.status == 'active' &&
                !workspace.isArchived,
          )
          .firstOrNull;
      if (!mounted || !HostSectionActivity.canNavigate(context)) return;
      if (main == null) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: const MobileText(
              'No active default workspace for this project.',
            ),
          ),
        );
        return;
      }
      await Navigator.of(context).push<void>(
        MaterialPageRoute(
          builder: (_) => WorkspaceTabsScreen(hostId: host.id, workspace: main),
        ),
      );
    } on Object catch (error) {
      if (mounted) _showError(context, error);
    }
  }

  @override
  Widget build(BuildContext context) {
    final state = ref.watch(projectsControllerProvider(host.id));
    final connection = ref.watch(hostConnectionControllerProvider(host.id));
    final source =
        connection is AsyncData &&
            !connection.isLoading &&
            connection.value?.isConnectionUsable == true
        ? connection.value
        : null;
    final snapshot = state.value;
    final sameSource =
        snapshot != null &&
        (snapshot.source == null
            ? state is AsyncData && !state.isLoading
            : identical(snapshot.source, source));
    final verified = sameSource && state is AsyncData && !state.isLoading;
    final showList = sameSource && !state.hasError && snapshot.supported;
    final canSleep =
        verified &&
        ref
                .watch(workspaceClientProvider(host.id))
                .value
                ?.supportsWorkspaceMutations ==
            true;
    final projects = state.value?.projects ?? const <ProjectSummary>[];
    final query = _query.text.trim().toLowerCase();
    final visible = projects
        .where(
          (project) =>
              project.name.toLowerCase().contains(query) ||
              project.repoPath.toLowerCase().contains(query),
        )
        .toList();
    final selected = projects
        .where((project) => _selected.contains(project.id))
        .toList();
    final allVisibleSelected =
        visible.isNotEmpty &&
        visible.every((project) => _selected.contains(project.id));
    return PopScope(
      canPop: !_busy && !_selecting,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop && _selecting && !_busy) _leaveSelection();
      },
      child: Scaffold(
        appBar: AppBar(
          leading: _selecting
              ? IconButton(
                  tooltip: mobileText(context, 'Exit selection'),
                  onPressed: _busy ? null : _leaveSelection,
                  icon: const Icon(Icons.close),
                )
              : null,
          title: Text(
            _selecting
                ? mobileText(context, '{count} selected', {
                    'count': selected.length,
                  })
                : mobileText(context, 'Projects'),
          ),
          actions: [
            if (state.value?.supported == true && !_selecting && canSleep)
              IconButton(
                tooltip: mobileText(context, 'Select projects'),
                onPressed: _busy || projects.isEmpty
                    ? null
                    : () => setState(() => _selecting = true),
                icon: const Icon(Icons.checklist),
              ),
            if (_selecting)
              IconButton(
                tooltip: allVisibleSelected
                    ? mobileText(context, 'Deselect visible projects')
                    : mobileText(context, 'Select visible projects'),
                onPressed: _busy || visible.isEmpty
                    ? null
                    : () => setState(() {
                        if (allVisibleSelected) {
                          _selected.removeAll(
                            visible.map((project) => project.id),
                          );
                        } else {
                          _selected.addAll(
                            visible.map((project) => project.id),
                          );
                        }
                      }),
                icon: Icon(
                  allVisibleSelected ? Icons.deselect : Icons.select_all,
                ),
              ),
          ],
        ),
        body: SafeArea(
          child: switch (state) {
            AsyncData(value: final snapshot) when !snapshot.supported =>
              const _UnsupportedState(),
            AsyncValue(value: final snapshot?) when showList =>
              MobileListViewport(
                key: ValueKey((host.id, snapshot.source, query)),
                scope: (host.id, MobileListKind.projects),
                source: snapshot.source,
                viewKey: query.isEmpty ? 'projects' : 'projects:$query',
                verified: verified,
                labels: visible.length > MobileListVisitCache.maxLabels
                    ? null
                    : [
                        for (final project in visible)
                          MobileListLabel(title: project.name),
                      ],
                builder: (scroll) => Stack(
                  children: [
                    IgnorePointer(
                      ignoring: !verified,
                      child: RefreshIndicator(
                        onRefresh: () async {
                          if (_busy) return;
                          ref.invalidate(projectsControllerProvider(host.id));
                          await ref.read(
                            projectsControllerProvider(host.id).future,
                          );
                        },
                        child: CustomScrollView(
                          controller: scroll,
                          physics: const AlwaysScrollableScrollPhysics(),
                          keyboardDismissBehavior:
                              ScrollViewKeyboardDismissBehavior.onDrag,
                          slivers: <Widget>[
                            SliverToBoxAdapter(
                              child: Padding(
                                padding: const EdgeInsets.fromLTRB(
                                  16,
                                  8,
                                  16,
                                  8,
                                ),
                                child: AleraSearchField(
                                  controller: _query,
                                  hintText: mobileText(
                                    context,
                                    'Search projects',
                                  ),
                                  onChanged: (_) => setState(() {}),
                                ),
                              ),
                            ),
                            if (!_selecting &&
                                !_busy &&
                                snapshot.cloneJobs.isNotEmpty)
                              SliverPadding(
                                padding: const EdgeInsets.fromLTRB(
                                  AleraTokens.spaceLg,
                                  AleraTokens.spaceLg,
                                  AleraTokens.spaceLg,
                                  0,
                                ),
                                sliver: SliverList.list(
                                  children: <Widget>[
                                    for (final job in snapshot.cloneJobs.take(
                                      5,
                                    ))
                                      _CloneJobCard(
                                        job: job,
                                        onCancel: job.isActive
                                            ? () => ref
                                                  .read(
                                                    projectsControllerProvider(
                                                      host.id,
                                                    ).notifier,
                                                  )
                                                  .cancelClone(job.id)
                                            : null,
                                        onOpen: job.workspaceId == null
                                            ? null
                                            : () => _openWorkspace(
                                                context,
                                                ref,
                                                job.workspaceId!,
                                              ),
                                      ),
                                  ],
                                ),
                              ),
                            if (snapshot.projects.isEmpty)
                              const SliverFillRemaining(
                                hasScrollBody: false,
                                child: _EmptyProjects(),
                              )
                            else if (visible.isEmpty)
                              const SliverFillRemaining(
                                hasScrollBody: false,
                                child: Center(
                                  child: const MobileText(
                                    'No matching projects',
                                  ),
                                ),
                              )
                            else
                              SliverPadding(
                                padding: const EdgeInsets.only(
                                  top: AleraTokens.spaceMd,
                                  bottom: AleraTokens.spaceXxl * 3,
                                ),
                                sliver: SliverList.builder(
                                  itemCount: visible.length,
                                  itemBuilder: (context, index) {
                                    final project = visible[index];
                                    if (_selecting) {
                                      return CheckboxListTile(
                                        key: ValueKey(project.id),
                                        value: _selected.contains(project.id),
                                        controlAffinity:
                                            ListTileControlAffinity.leading,
                                        title: Text(
                                          project.name,
                                          maxLines: 2,
                                          overflow: TextOverflow.ellipsis,
                                        ),
                                        subtitle: Text(
                                          project.repoPath,
                                          maxLines: 1,
                                          overflow: TextOverflow.ellipsis,
                                        ),
                                        onChanged: _busy
                                            ? null
                                            : (_) => _toggleProject(project.id),
                                      );
                                    }
                                    return _ProjectListTile(
                                      project: project,
                                      onOpen: _busy
                                          ? null
                                          : () => _openProject(project),
                                      onSelect: canSleep && !_busy
                                          ? () => _toggleProject(project.id)
                                          : null,
                                      canSleep: canSleep && !_busy,
                                      enabled: !_busy,
                                      onAction: (action) =>
                                          _handleProjectAction(
                                            context,
                                            ref,
                                            project,
                                            action,
                                          ),
                                    );
                                  },
                                ),
                              ),
                          ],
                        ),
                      ),
                    ),
                    if (!verified)
                      const Positioned(
                        top: 0,
                        left: 0,
                        right: 0,
                        child: LinearProgressIndicator(minHeight: 2),
                      ),
                  ],
                ),
              ),
            AsyncError(:final error) => _ErrorState(
              error: error,
              onRetry: () => unawaited(
                ref
                    .read(hostConnectionControllerProvider(host.id).notifier)
                    .reconnectNow(),
              ),
            ),
            _ => MobileCachedListPreview(
              scope: (host.id, MobileListKind.projects),
              source: source,
              viewKey: query.isEmpty ? 'projects' : 'projects:$query',
              fallback: const Center(child: CircularProgressIndicator()),
            ),
          },
        ),
        bottomNavigationBar: _selecting || _busy
            ? SafeArea(
                child: Padding(
                  padding: const EdgeInsets.fromLTRB(16, 8, 16, 12),
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      if (_progress != null) ...[
                        const LinearProgressIndicator(),
                        const SizedBox(height: 8),
                        Text(_progress!, textAlign: TextAlign.center),
                      ] else
                        FilledButton.icon(
                          onPressed: _busy || selected.isEmpty || !canSleep
                              ? null
                              : () => _sleepProjects(selected),
                          icon: const Icon(Icons.bedtime_outlined),
                          label: Text(
                            mobileText(context, 'Sleep {count} selected', {
                              'count': selected.length,
                            }),
                          ),
                        ),
                    ],
                  ),
                ),
              )
            : null,
        floatingActionButton:
            verified && state.value?.supported == true && !_selecting && !_busy
            ? FloatingActionButton.extended(
                onPressed: () => _addProject(context, ref),
                icon: const Icon(Icons.add),
                label: const MobileText('Add Project'),
              )
            : null,
      ),
    );
  }

  Future<void> _addProject(BuildContext context, WidgetRef ref) async {
    final choice = await showAddProjectSheet(context);
    if (!context.mounted ||
        choice == null ||
        !HostSectionActivity.canNavigate(context)) {
      return;
    }
    switch (choice) {
      case AddProjectChoice.existingFolder:
        final path = await Navigator.of(context).push<String>(
          MaterialPageRoute<String>(
            builder: (_) => RemoteDirectoryPickerScreen(
              hostId: host.id,
              actionLabel: mobileText(context, 'Choose Project'),
            ),
          ),
        );
        if (!context.mounted ||
            path == null ||
            !HostSectionActivity.canNavigate(context)) {
          return;
        }
        final name = await showOptionalProjectNameDialog(context, path);
        if (!context.mounted ||
            name == null ||
            !HostSectionActivity.canNavigate(context)) {
          return;
        }
        try {
          final result = await ref
              .read(projectsControllerProvider(host.id).notifier)
              .registerProject(path: path, name: name);
          if (context.mounted && HostSectionActivity.canNavigate(context)) {
            await Navigator.of(context).push<void>(
              MaterialPageRoute<void>(
                builder: (_) => WorkspaceTabsScreen(
                  hostId: host.id,
                  workspace: result.mainWorkspace,
                ),
              ),
            );
          }
        } on Object catch (error) {
          if (context.mounted) _showError(context, error);
        }
      case AddProjectChoice.cloneRepository:
        final draft = await showDialog<CloneProjectDraft>(
          context: context,
          builder: (_) => CloneProjectDialog(hostId: host.id),
        );
        if (!context.mounted ||
            draft == null ||
            !HostSectionActivity.canNavigate(context)) {
          return;
        }
        try {
          await ref
              .read(projectsControllerProvider(host.id).notifier)
              .startClone(
                url: draft.url,
                parentPath: draft.parentPath,
                directoryName: draft.directoryName,
                name: draft.projectName,
              );
        } on Object catch (error) {
          if (context.mounted) _showError(context, error);
        }
    }
  }

  Future<void> _handleProjectAction(
    BuildContext context,
    WidgetRef ref,
    ProjectSummary project,
    _ProjectAction action,
  ) async {
    switch (action) {
      case _ProjectAction.rename:
        final name = await showDialog<String>(
          context: context,
          builder: (_) => AleraRenameDialog(
            title: mobileText(context, 'Rename Project'),
            labelText: mobileText(context, 'Project Name'),
            initialValue: project.name,
          ),
        );
        if (name == null) return;
        try {
          await ref
              .read(projectsControllerProvider(host.id).notifier)
              .renameProject(project.id, name);
        } on Object catch (error) {
          if (context.mounted) _showError(context, error);
        }
      case _ProjectAction.setup:
        await Navigator.of(context).push<void>(
          MaterialPageRoute<void>(
            builder: (_) =>
                ProjectSetupScreen(hostId: host.id, project: project),
          ),
        );
      case _ProjectAction.sleep:
        await _sleepProjects([project]);
      case _ProjectAction.remove:
        try {
          var confirmRemoval = true;
          try {
            confirmRemoval = (await ref.read(
              hostSettingsControllerProvider(host.id).future,
            )).confirmProjectRemoval;
          } on Object {
            // Older runtimes retain the safe confirmation behavior.
          }
          if (!confirmRemoval) {
            await ref
                .read(projectsControllerProvider(host.id).notifier)
                .removeProject(project.id);
            return;
          }
          final preview = await ref
              .read(projectsControllerProvider(host.id).notifier)
              .previewRemoval(project.id);
          if (!context.mounted || !HostSectionActivity.canNavigate(context)) {
            return;
          }
          final confirmed = await showDialog<bool>(
            context: context,
            builder: (context) => AlertDialog(
              title: const MobileText('Remove Project'),
              content: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(project.name),
                  const SizedBox(height: 8),
                  Text(
                    mobileText(
                      context,
                      '{workspaces} workspaces, {tabs} tabs, {sessions} active sessions.',
                      {
                        'workspaces': preview.workspaceCount,
                        'tabs': preview.tabCount,
                        'sessions': preview.activeSessionCount,
                      },
                    ),
                  ),
                  const SizedBox(height: 8),
                  const MobileText(
                    'Files and worktrees on the host will not be deleted.',
                  ),
                ],
              ),
              actions: <Widget>[
                TextButton(
                  onPressed: () => Navigator.of(context).pop(false),
                  child: const MobileText('Cancel'),
                ),
                FilledButton(
                  onPressed: () => Navigator.of(context).pop(true),
                  child: const MobileText('Remove Project'),
                ),
              ],
            ),
          );
          if (confirmed == true) {
            await ref
                .read(projectsControllerProvider(host.id).notifier)
                .removeProject(project.id);
          }
        } on Object catch (error) {
          if (context.mounted) _showError(context, error);
        }
    }
  }

  Future<void> _openWorkspace(
    BuildContext context,
    WidgetRef ref,
    String workspaceId,
  ) async {
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(host.id).future,
      );
      final workspaces = await client.listWorkspaces();
      final workspace = workspaces
          .where((item) => item.id == workspaceId)
          .first;
      if (context.mounted && HostSectionActivity.canNavigate(context)) {
        await Navigator.of(context).push<void>(
          MaterialPageRoute<void>(
            builder: (_) =>
                WorkspaceTabsScreen(hostId: host.id, workspace: workspace),
          ),
        );
      }
    } on Object catch (error) {
      if (context.mounted) _showError(context, error);
    }
  }

  void _showError(BuildContext context, Object error) {
    _logger.warning('Project operation failed.', error, StackTrace.current);
    ScaffoldMessenger.of(context).showSnackBar(
      SnackBar(
        content: const MobileText(
          'Could not update the project. Check the host connection and retry.',
        ),
      ),
    );
  }
}

class const _ProjectListTile({
  required final ProjectSummary project,
  required final ValueChanged<_ProjectAction> onAction,
  required final VoidCallback? onOpen,
  required final VoidCallback? onSelect,
  required final bool canSleep,
  required final bool enabled,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return ListTile(
      onTap: onOpen,
      onLongPress: onSelect,
      leading: Icon(
        project.kind == 'folder'
            ? Icons.folder_outlined
            : Icons.account_tree_outlined,
      ),
      title: Text(project.name, overflow: .ellipsis),
      subtitle: Text(
        project.repoPath,
        overflow: .ellipsis,
        style: const TextStyle(fontFamily: AleraTokens.monoFontFamily),
      ),
      trailing: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          IconButton(
            tooltip: mobileText(context, 'Project Setup'),
            onPressed: enabled ? () => onAction(_ProjectAction.setup) : null,
            icon: const Icon(Icons.settings_outlined),
          ),
          PopupMenuButton<_ProjectAction>(
            tooltip: mobileText(context, 'Project actions'),
            enabled: enabled,
            onSelected: onAction,
            itemBuilder: (menuContext) => <PopupMenuEntry<_ProjectAction>>[
              PopupMenuItem(
                value: .rename,
                child: Text(mobileText(menuContext, 'Rename')),
              ),
              if (canSleep)
                PopupMenuItem(
                  value: .sleep,
                  child: Text(mobileText(menuContext, 'Sleep Project')),
                ),
              PopupMenuItem(
                value: .remove,
                child: Text(mobileText(menuContext, 'Remove Project')),
              ),
            ],
          ),
        ],
      ),
    );
  }
}

class const _CloneJobCard({
  required final ProjectCloneJob job,
  required final VoidCallback? onCancel,
  required final VoidCallback? onOpen,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final progress = job.progressPercent;
    return Card(
      child: Padding(
        padding: AleraTokens.contentPadding,
        child: Column(
          crossAxisAlignment: .stretch,
          children: <Widget>[
            Row(
              children: <Widget>[
                Icon(
                  job.status == ProjectCloneJobStatus.completed
                      ? Icons.check_circle_outline
                      : job.status == ProjectCloneJobStatus.failed
                      ? Icons.error_outline
                      : Icons.downloading_outlined,
                  color: job.status == ProjectCloneJobStatus.completed
                      ? AleraTokens.success
                      : job.status == ProjectCloneJobStatus.failed
                      ? AleraTokens.error
                      : AleraTokens.info,
                ),
                const SizedBox(width: AleraTokens.spaceSm),
                Expanded(
                  child: Text(
                    job.message ?? mobileText(context, 'Clone job'),
                    style: Theme.of(context).textTheme.titleSmall,
                  ),
                ),
                if (progress != null) Text('$progress%'),
              ],
            ),
            const SizedBox(height: AleraTokens.spaceSm),
            if (job.isActive)
              LinearProgressIndicator(
                value: progress == null ? null : progress / 100,
              ),
            Text(
              job.destinationPath,
              overflow: .ellipsis,
              style: Theme.of(context).textTheme.bodySmall?.copyWith(
                fontFamily: AleraTokens.monoFontFamily,
                color: AleraTokens.foregroundMuted,
              ),
            ),
            if (job.error != null)
              Text(
                job.error!,
                style: const TextStyle(color: AleraTokens.error),
              ),
            if (onCancel != null || onOpen != null)
              Align(
                alignment: Alignment.centerRight,
                child: onCancel != null
                    ? TextButton(
                        onPressed: onCancel,
                        child: const MobileText('Cancel'),
                      )
                    : TextButton(
                        onPressed: onOpen,
                        child: const MobileText('Open Workspace'),
                      ),
              ),
          ],
        ),
      ),
    );
  }
}

class const _UnsupportedState() extends StatelessWidget {
  @override
  Widget build(BuildContext context) => const Center(
    child: Padding(
      padding: AleraTokens.contentPadding,
      child: const MobileText(
        'Update the Alera runtime to manage projects from mobile.',
        textAlign: .center,
      ),
    ),
  );
}

class const _EmptyProjects() extends StatelessWidget {
  @override
  Widget build(BuildContext context) => const Center(
    child: Column(
      mainAxisSize: .min,
      children: <Widget>[
        Icon(Icons.create_new_folder_outlined, size: AleraTokens.emptyIcon),
        SizedBox(height: AleraTokens.spaceLg),
        const MobileText('No projects'),
        SizedBox(height: AleraTokens.spaceSm),
        const MobileText('Add a folder or clone a repository'),
      ],
    ),
  );
}

class const _ErrorState({
  required final Object error,
  required final VoidCallback onRetry,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Center(
    child: Padding(
      padding: AleraTokens.contentPadding,
      child: Column(
        mainAxisSize: .min,
        children: <Widget>[
          Text(
            mobileText(context, 'Could not load projects: {error}', {
              'error': error,
            }),
            textAlign: .center,
          ),
          const SizedBox(height: AleraTokens.spaceLg),
          FilledButton(
            onPressed: onRetry,
            child: const MobileText('Try Again'),
          ),
        ],
      ),
    ),
  );
}
