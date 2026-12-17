import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_dropdown_field.dart';
import 'package:alera_mobile/src/features/runtime/domain/agent_profile_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/workbench/presentation/agent_identity_icon.dart';
import 'package:flutter/material.dart';

typedef MobileExistingTabsAgentSelection = ({
  WorkspaceSummary workspace,
  MobileAgentTerminalChoice agent,
});

String _worktreeLabel(WorkspaceSummary workspace) {
  final branch = workspace.branch?.trim();
  if (branch != null && branch.isNotEmpty && branch != workspace.name) {
    return '${workspace.name} ($branch)';
  }
  return workspace.name;
}

String _agentChoiceLabel(MobileAgentTerminalChoice choice) {
  if (choice.kind == MobileAgentTerminalKind.profile) {
    return '${choice.name} (${agentDisplayName(choice.agentType)})';
  }
  return choice.name;
}

Future<MobileExistingTabsAgentSelection?> showMobileExistingTabsNewAgentDialog(
  BuildContext context, {
  required List<ProjectSummary> projects,
  required List<WorkspaceSummary> workspaces,
  required MobileAgentTerminalCatalog catalog,
  WorkspaceSummary? initialWorkspace,
}) async {
  final activeWorkspaces = workspaces
      .where(
        (workspace) => !workspace.isArchived && workspace.status == 'active',
      )
      .toList();
  final workspacesByProject = <String, List<WorkspaceSummary>>{};
  for (final workspace in activeWorkspaces) {
    workspacesByProject
        .putIfAbsent(workspace.projectId, () => <WorkspaceSummary>[])
        .add(workspace);
  }
  for (final group in workspacesByProject.values) {
    group.sort((a, b) {
      if (a.isMain != b.isMain) return a.isMain ? -1 : 1;
      return a.name.toLowerCase().compareTo(b.name.toLowerCase());
    });
  }
  final projectNames = <String, String>{
    for (final project in projects) project.id: project.name,
  };
  final projectIds = workspacesByProject.keys.toList()
    ..sort(
      (a, b) => (projectNames[a] ?? a).toLowerCase().compareTo(
        (projectNames[b] ?? b).toLowerCase(),
      ),
    );
  final agentChoices = <MobileAgentTerminalChoice>[
    ...catalog.installed,
    ...catalog.profiles,
  ];
  if (projectIds.isEmpty || agentChoices.isEmpty) {
    return null;
  }

  String? selectedProjectId;
  String? selectedWorkspaceId;
  if (initialWorkspace != null &&
      workspacesByProject[initialWorkspace.projectId]?.any(
            (workspace) => workspace.id == initialWorkspace.id,
          ) ==
          true) {
    selectedProjectId = initialWorkspace.projectId;
    selectedWorkspaceId = initialWorkspace.id;
  } else if (projectIds.length == 1) {
    selectedProjectId = projectIds.single;
    final onlyProjectWorkspaces = workspacesByProject[selectedProjectId]!;
    if (onlyProjectWorkspaces.length == 1) {
      selectedWorkspaceId = onlyProjectWorkspaces.single.id;
    }
  }
  MobileAgentTerminalChoice? selectedAgent = agentChoices.length == 1
      ? agentChoices.single
      : null;

  return showDialog<MobileExistingTabsAgentSelection>(
    context: context,
    builder: (context) => StatefulBuilder(
      builder: (context, update) {
        final projectWorkspaces = selectedProjectId == null
            ? const <WorkspaceSummary>[]
            : (workspacesByProject[selectedProjectId] ??
                  const <WorkspaceSummary>[]);
        final selectedWorkspace = projectWorkspaces
            .where((workspace) => workspace.id == selectedWorkspaceId)
            .firstOrNull;
        return AlertDialog(
          title: const MobileText('New Agent'),
          content: SingleChildScrollView(
            child: Column(
              mainAxisSize: .min,
              crossAxisAlignment: .stretch,
              children: <Widget>[
                AleraDropdownField<String>(
                  key: const ValueKey('existing-tabs-agent-project'),
                  value: selectedProjectId,
                  labelText: mobileText(context, 'Project'),
                  hintText: mobileText(context, 'Select Project'),
                  filterable: true,
                  filterHintText: mobileText(context, 'Search Projects'),
                  entries: <AleraDropdownFieldEntry<String>>[
                    for (final projectId in projectIds)
                      AleraDropdownFieldEntry<String>(
                        value: projectId,
                        label: projectNames[projectId] ?? projectId,
                      ),
                  ],
                  onChanged: (projectId) => update(() {
                    selectedProjectId = projectId;
                    final nextWorkspaces =
                        workspacesByProject[projectId] ??
                        const <WorkspaceSummary>[];
                    selectedWorkspaceId = nextWorkspaces.length == 1
                        ? nextWorkspaces.single.id
                        : null;
                  }),
                ),
                const SizedBox(height: AleraTokens.space16),
                AleraDropdownField<String>(
                  key: const ValueKey('existing-tabs-agent-worktree'),
                  value: selectedWorkspace?.id,
                  labelText: mobileText(context, 'Worktree'),
                  hintText: mobileText(context, 'Select Worktree'),
                  enabled:
                      selectedProjectId != null && projectWorkspaces.isNotEmpty,
                  filterable: true,
                  filterHintText: mobileText(context, 'Search Worktrees'),
                  entries: <AleraDropdownFieldEntry<String>>[
                    for (final workspace in projectWorkspaces)
                      AleraDropdownFieldEntry<String>(
                        value: workspace.id,
                        label: _worktreeLabel(workspace),
                      ),
                  ],
                  onChanged: (workspaceId) =>
                      update(() => selectedWorkspaceId = workspaceId),
                ),
                const SizedBox(height: AleraTokens.space16),
                AleraDropdownField<MobileAgentTerminalChoice>(
                  key: const ValueKey('existing-tabs-agent-type'),
                  value: selectedAgent,
                  labelText: mobileText(context, 'Agent Type'),
                  hintText: mobileText(context, 'Select Agent Type'),
                  filterable: true,
                  filterHintText: mobileText(
                    context,
                    'Search Agents or Profiles',
                  ),
                  entries: <AleraDropdownFieldEntry<MobileAgentTerminalChoice>>[
                    for (final choice in agentChoices)
                      AleraDropdownFieldEntry<MobileAgentTerminalChoice>(
                        value: choice,
                        label: _agentChoiceLabel(choice),
                        leading: AgentIdentityIcon(
                          agentType: choice.agentType,
                          size: AleraTokens.space20,
                        ),
                      ),
                  ],
                  onChanged: (choice) => update(() => selectedAgent = choice),
                ),
              ],
            ),
          ),
          actions: <Widget>[
            TextButton(
              onPressed: () => Navigator.of(context).pop(),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              onPressed: selectedWorkspace == null || selectedAgent == null
                  ? null
                  : () => Navigator.of(context).pop((
                      workspace: selectedWorkspace,
                      agent: selectedAgent!,
                    )),
              child: const MobileText('Open Agent'),
            ),
          ],
        );
      },
    ),
  );
}

Future<MobileAgentTerminalChoice?> showMobileWorktreeAgentPickerSheet(
  BuildContext context, {
  required String projectName,
  required WorkspaceSummary workspace,
  required MobileAgentTerminalCatalog catalog,
}) {
  return showModalBottomSheet<MobileAgentTerminalChoice>(
    context: context,
    showDragHandle: true,
    isScrollControlled: true,
    useSafeArea: true,
    builder: (context) => SafeArea(
      top: false,
      child: ConstrainedBox(
        constraints: BoxConstraints(
          maxHeight: MediaQuery.sizeOf(context).height * .72,
        ),
        child: ListView(
          shrinkWrap: true,
          children: <Widget>[
            ListTile(
              title: MobileText(
                'Open Agent in This Worktree',
                style: Theme.of(context).textTheme.titleMedium,
              ),
              subtitle: Text(
                '$projectName / ${_worktreeLabel(workspace)}',
                maxLines: 2,
                overflow: .ellipsis,
              ),
            ),
            const Divider(height: 1),
            if (catalog.installed.isEmpty && catalog.profiles.isEmpty)
              const ListTile(
                title: MobileText('No Agent CLIs detected on this Host'),
              )
            else ...<Widget>[
              if (catalog.installed.isNotEmpty) ...<Widget>[
                Padding(
                  padding: const EdgeInsets.fromLTRB(
                    AleraTokens.space16,
                    AleraTokens.space12,
                    AleraTokens.space16,
                    AleraTokens.space4,
                  ),
                  child: MobileText(
                    'Installed Agents',
                    style: Theme.of(context).textTheme.titleSmall,
                  ),
                ),
                for (final agent in catalog.installed)
                  ListTile(
                    key: ValueKey(
                      'worktree-agent-choice-${agent.kind.name}-${agent.id}',
                    ),
                    leading: AgentIdentityIcon(
                      agentType: agent.agentType,
                      size: AleraTokens.space24,
                    ),
                    title: Text(agent.name, maxLines: 2, overflow: .ellipsis),
                    onTap: () => Navigator.of(context).pop(agent),
                  ),
              ],
              if (catalog.profiles.isNotEmpty) ...<Widget>[
                if (catalog.installed.isNotEmpty) const Divider(height: 1),
                Padding(
                  padding: const EdgeInsets.fromLTRB(
                    AleraTokens.space16,
                    AleraTokens.space12,
                    AleraTokens.space16,
                    AleraTokens.space4,
                  ),
                  child: MobileText(
                    'Saved Agent Profiles',
                    style: Theme.of(context).textTheme.titleSmall,
                  ),
                ),
                for (final profile in catalog.profiles)
                  ListTile(
                    key: ValueKey(
                      'worktree-agent-choice-${profile.kind.name}-${profile.id}',
                    ),
                    leading: AgentIdentityIcon(
                      agentType: profile.agentType,
                      size: AleraTokens.space24,
                    ),
                    title: Text(profile.name, maxLines: 2, overflow: .ellipsis),
                    subtitle: Text(agentDisplayName(profile.agentType)),
                    onTap: () => Navigator.of(context).pop(profile),
                  ),
              ],
            ],
          ],
        ),
      ),
    ),
  );
}
