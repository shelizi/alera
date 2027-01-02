import 'package:alera/src/features/projects/domain/project_config.dart';
import 'package:alera/src/features/settings/presentation/panes/project_config_editor.dart';
import 'package:alera/src/shared/git_hosting/domain/git_hosting_provider.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// What the user typed into the settings of one project and may not have saved.
class ProjectConfigDraft {
  new fromConfig(ProjectConfig config)
    : sourceSignature = projectConfigSignature(config),
      copyRules = <EditableCopyRule>[
        for (final rule in config.worktree.copy)
          EditableCopyRule(
            from: rule.from,
            to: rule.to ?? '',
            overwrite: rule.overwrite,
          ),
      ],
      setupCommands = <String>[...config.worktree.setup],
      promptAppend = config.newWorkspace.promptAppend,
      dispatchInstructions = config.dispatchInstructions ?? '',
      gitHostingProvider = config.gitHostingProvider {
    savedState = state;
  }

  /// The stored configuration this draft was read from.
  String sourceSignature;

  /// [state] as it was last read or saved.
  late String savedState;

  List<EditableCopyRule> copyRules;
  List<String> setupCommands;
  String promptAppend;
  String dispatchInstructions;
  GitHostingProvider? gitHostingProvider;
  String? saveError;

  /// Everything the user can change, as one comparable text.
  String get state => <Object?>[
    for (final rule in copyRules) ...<Object?>[
      'copy',
      rule.from,
      rule.to,
      rule.overwrite,
    ],
    for (final command in setupCommands) ...<Object?>['setup', command],
    'prompt',
    promptAppend,
    'dispatch',
    dispatchInstructions,
    gitHostingProvider?.name,
  ].join('\u{1f}');

  bool get isUnsaved => state != savedState;
}

/// The drafts of the projects, which outlive the settings dialog so that
/// closing it or opening another page loses nothing that was typed.
class ProjectConfigDrafts {
  static final Expando<ProjectConfigDrafts> _byContainer =
      Expando<ProjectConfigDrafts>();

  static ProjectConfigDrafts of(ProviderContainer container) =>
      _byContainer[container] ??= ProjectConfigDrafts();

  final Map<String, ProjectConfigDraft> _drafts =
      <String, ProjectConfigDraft>{};

  ProjectConfigDraft? operator [](String? projectId) => _drafts[projectId];

  /// The draft to edit: the one with unsaved input, or else one that follows
  /// [config].
  ProjectConfigDraft open(String projectId, ProjectConfig config) {
    final existing = _drafts[projectId];
    if (existing != null &&
        (existing.isUnsaved ||
            existing.sourceSignature == projectConfigSignature(config))) {
      return existing;
    }
    return _drafts[projectId] = ProjectConfigDraft.fromConfig(config);
  }

  void discard(String projectId) => _drafts.remove(projectId);
}
