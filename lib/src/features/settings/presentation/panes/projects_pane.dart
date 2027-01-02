import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/providers.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/feedback/alera_empty_state.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/design_system/layout/alera_master_detail.dart';
import 'package:alera/src/design_system/surfaces/alera_panel.dart';
import 'package:alera/src/features/projects/domain/project.dart';
import 'package:alera/src/features/projects/domain/project_config.dart';
import 'package:alera/src/features/projects/domain/project_config_paths.dart';
import 'package:alera/src/features/projects/domain/project_selection_order.dart';
import 'package:alera/src/features/automations/presentation/automation_policy_sections.dart';
import 'package:alera/src/shared/git_hosting/domain/git_hosting_provider.dart';
import 'package:alera/src/features/settings/presentation/panes/project_config_drafts.dart';
import 'package:alera/src/features/settings/presentation/panes/project_config_editor.dart';
import 'package:alera/src/features/settings/presentation/panes/project_config_editor_loader.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

class const ProjectSettingsPane({super.key, final String? initialProjectId})
    extends ConsumerStatefulWidget {
  @override
  ConsumerState<ProjectSettingsPane> createState() =>
      _ProjectSettingsPaneState();
}

class _ProjectSettingsPaneState extends ConsumerState<ProjectSettingsPane> {
  String? _selectedProjectId;
  String? _editingProjectId;
  late final ProjectConfigDrafts _drafts = ProjectConfigDrafts.of(
    ProviderScope.containerOf(context, listen: false),
  );
  final Map<String, Future<ProjectConfig?>> _repoConfigFutures =
      <String, Future<ProjectConfig?>>{};
  bool _saving = false;

  @override
  void initState() {
    super.initState();
    _selectedProjectId = widget.initialProjectId;
  }

  @override
  Widget build(BuildContext context) {
    final projectsAsync = ref.watch(projectListProvider);
    final overridesAsync = ref.watch(projectConfigOverridesProvider);

    return projectsAsync.when(
      loading: () => const Center(child: CircularProgressIndicator()),
      error: (error, _) => _ProjectSettingsError(message: error.toString()),
      data: (projects) {
        if (projects.isEmpty) {
          return const AleraEmptyState(
            icon: AleraIcons.folderOff,
            title: 'No projects',
            message: 'Add a project before configuring workspace setup.',
          );
        }
        final orderedProjects = sortProjectsForSelection(projects);
        final selected = _selectedProject(orderedProjects);
        return overridesAsync.when(
          loading: () => const Center(child: CircularProgressIndicator()),
          error: (error, _) => _ProjectSettingsError(message: error.toString()),
          data: (overrides) {
            return AleraMasterDetail(
              masterTitle: 'Projects',
              master: SingleChildScrollView(
                child: _ProjectConfigProjectList(
                  projects: orderedProjects,
                  selectedProjectId: selected.id,
                  overrideProjectIds: overrides.keys.toSet(),
                  unsavedProjectIds: <String>{
                    for (final project in orderedProjects)
                      if (_drafts[project.id]?.isUnsaved ?? false) project.id,
                  },
                  onSelect: (project) {
                    setState(() => _selectedProjectId = project.id);
                  },
                ),
              ),
              detail: SingleChildScrollView(
                child: Column(
                  crossAxisAlignment: .stretch,
                  children: <Widget>[
                    ProjectConfigEditorLoader(
                      // Fields must not carry text over to another project.
                      key: ValueKey<String>('project-config-${selected.id}'),
                      project: selected,
                      unsaved: () => _drafts[selected.id]?.isUnsaved ?? false,
                      overrideConfig: overrides[selected.id],
                      repoConfigFuture: _repoConfigFuture(selected),
                      saveError: _drafts[selected.id]?.saveError,
                      saving: _saving,
                      seedEditor: _seedEditor,
                      updateCopyRule: _updateCopyRule,
                      removeCopyRule: _removeCopyRule,
                      addCopyRule: _addCopyRule,
                      updateSetupCommand: _updateSetupCommand,
                      removeSetupCommand: _removeSetupCommand,
                      addSetupCommand: _addSetupCommand,
                      onPromptAppendChanged: _setPromptAppend,
                      onDispatchInstructionsChanged: _setDispatchInstructions,
                      saveOverride: _saveOverride,
                      useRepoFile: overrides.containsKey(selected.id)
                          ? () => _useRepoFile(selected)
                          : null,
                      onGitHostingProviderChanged: _setGitHostingProvider,
                    ),
                    const SizedBox(height: AleraTokens.space16),
                    AutomationProjectPolicySection(
                      // It reads its policy once, so each project gets its own.
                      key: ValueKey<String>('automation-policy-${selected.id}'),
                      projectId: selected.id,
                    ),
                  ],
                ),
              ),
            );
          },
        );
      },
    );
  }

  Project _selectedProject(List<Project> projects) {
    final selectedId = _selectedProjectId;
    if (selectedId != null) {
      for (final project in projects) {
        if (project.id == selectedId) {
          return project;
        }
      }
    }
    return projects.first;
  }

  Future<ProjectConfig?> _repoConfigFuture(Project project) {
    return _repoConfigFutures.putIfAbsent(project.id, () {
      return ref.read(projectConfigServiceProvider).loadRepoFile(project);
    });
  }

  ({
    List<EditableCopyRule> copyRules,
    List<String> setupCommands,
    String promptAppend,
    String dispatchInstructions,
    GitHostingProvider? gitHostingProvider,
  })
  _seedEditor({required Project project, required ProjectConfig config}) {
    _editingProjectId = project.id;
    final draft = _drafts.open(project.id, config);
    return (
      copyRules: draft.copyRules,
      setupCommands: draft.setupCommands,
      promptAppend: draft.promptAppend,
      dispatchInstructions: draft.dispatchInstructions,
      gitHostingProvider: draft.gitHostingProvider,
    );
  }

  void _edit(void Function(ProjectConfigDraft draft) change) {
    final draft = _drafts[_editingProjectId];
    if (draft != null) {
      setState(() => change(draft));
    }
  }

  void _setGitHostingProvider(GitHostingProvider? provider) {
    _edit((draft) => draft.gitHostingProvider = provider);
  }

  void _setPromptAppend(String value) {
    _edit((draft) => draft.promptAppend = value);
  }

  void _setDispatchInstructions(String value) {
    _edit((draft) => draft.dispatchInstructions = value);
  }

  void _updateCopyRule(int index, EditableCopyRule rule) {
    _edit((draft) {
      draft.copyRules = <EditableCopyRule>[...draft.copyRules]..[index] = rule;
    });
  }

  void _removeCopyRule(int index) {
    _edit((draft) {
      draft.copyRules = <EditableCopyRule>[...draft.copyRules]..removeAt(index);
    });
  }

  void _addCopyRule() {
    _edit((draft) {
      draft.copyRules = <EditableCopyRule>[
        ...draft.copyRules,
        const EditableCopyRule(),
      ];
    });
  }

  void _updateSetupCommand(int index, String command) {
    _edit((draft) {
      draft.setupCommands = <String>[...draft.setupCommands]..[index] = command;
    });
  }

  void _removeSetupCommand(int index) {
    _edit((draft) {
      draft.setupCommands = <String>[...draft.setupCommands]..removeAt(index);
    });
  }

  void _addSetupCommand() {
    _edit((draft) {
      draft.setupCommands = <String>[...draft.setupCommands, ''];
    });
  }

  Future<void> _saveOverride(Project project) async {
    final draft = _drafts[project.id];
    if (draft == null) {
      return;
    }
    final config = _buildConfig(draft);
    if (config == null) {
      return;
    }
    // Input typed while the save runs stays unsaved.
    final saved = draft.state;
    setState(() {
      _saving = true;
      draft.saveError = null;
    });
    try {
      await ref
          .read(projectConfigServiceProvider)
          .saveUiOverride(projectId: project.id, config: config);
      draft
        ..savedState = saved
        ..sourceSignature = projectConfigSignature(config);
    } catch (error) {
      draft.saveError = error.toString();
    }
    if (mounted) {
      setState(() => _saving = false);
    }
  }

  Future<void> _useRepoFile(Project project) async {
    final draft = _drafts[project.id];
    setState(() {
      _saving = true;
      draft?.saveError = null;
    });
    try {
      await ref.read(projectConfigServiceProvider).removeUiOverride(project.id);
      _drafts.discard(project.id);
      _repoConfigFutures.remove(project.id);
    } catch (error) {
      draft?.saveError = error.toString();
    }
    if (mounted) {
      setState(() => _saving = false);
    }
  }

  ProjectConfig? _buildConfig(ProjectConfigDraft draft) {
    final copyRules = <WorktreeCopyRule>[];
    for (final rule in draft.copyRules) {
      final from = rule.from.trim();
      final to = rule.to.trim();
      if (from.isEmpty && to.isEmpty) {
        continue;
      }
      if (from.isEmpty) {
        setState(() => draft.saveError = 'Copy source is required');
        return null;
      }
      try {
        copyRules.add(
          WorktreeCopyRule(
            from: normalizeProjectConfigPath(from, 'copy source'),
            to: to.isEmpty
                ? null
                : normalizeProjectConfigPath(to, 'copy destination'),
            overwrite: rule.overwrite,
          ),
        );
      } on ProjectConfigPathException catch (error) {
        setState(() => draft.saveError = error.message);
        return null;
      }
    }

    return ProjectConfig(
      worktree: WorktreeSetupConfig(
        copy: copyRules,
        setup: <String>[
          for (final command in draft.setupCommands)
            if (command.trim().isNotEmpty) command.trim(),
        ],
      ),
      newWorkspace: NewWorkspaceConfig(promptAppend: draft.promptAppend.trim()),
      gitHostingProvider: draft.gitHostingProvider,
      dispatchInstructions: draft.dispatchInstructions.trim().isEmpty
          ? null
          : draft.dispatchInstructions.trim(),
    );
  }
}

class const _ProjectConfigProjectList({
  required final List<Project> projects,
  required final String selectedProjectId,
  required final Set<String> overrideProjectIds,
  required final Set<String> unsavedProjectIds,
  required final ValueChanged<Project> onSelect,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return AleraPanel(
      children: <Widget>[
        for (final project in projects)
          InkWell(
            onTap: () => onSelect(project),
            mouseCursor: SystemMouseCursors.click,
            child: Container(
              padding: const EdgeInsets.all(AleraTokens.space12),
              color: project.id == selectedProjectId
                  ? AleraTokens.accentSubtle
                  : Colors.transparent,
              child: Row(
                children: <Widget>[
                  Icon(
                    AleraIcons.folderSpecial,
                    size: 16,
                    color: project.id == selectedProjectId
                        ? AleraTokens.accent
                        : AleraTokens.foregroundMuted,
                  ),
                  const SizedBox(width: AleraTokens.space8),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: .start,
                      children: <Widget>[
                        Text(
                          project.name,
                          overflow: .ellipsis,
                          style: theme.textTheme.bodyMedium?.copyWith(
                            color: AleraTokens.foreground,
                            fontWeight: .w500,
                          ),
                        ),
                        const SizedBox(height: AleraTokens.space2),
                        Text(
                          <String>[
                            context.tr(
                              overrideProjectIds.contains(project.id)
                                  ? 'UI Override'
                                  : 'Repo File',
                            ),
                            if (unsavedProjectIds.contains(project.id))
                              context.tr('Unsaved'),
                          ].join(' · '),
                          overflow: .ellipsis,
                          style: theme.textTheme.labelSmall?.copyWith(
                            color: unsavedProjectIds.contains(project.id)
                                ? AleraTokens.warning
                                : AleraTokens.foregroundMuted,
                          ),
                        ),
                      ],
                    ),
                  ),
                ],
              ),
            ),
          ),
      ],
    );
  }
}

class const _ProjectSettingsError({required final String message})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Text(
      message,
      style: theme.textTheme.bodySmall?.copyWith(color: AleraTokens.error),
    );
  }
}
