import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_dropdown_field.dart';
import 'package:alera_mobile/src/features/runtime/domain/agent_profile_summary.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_dashboard_actions.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:flutter/material.dart';

Future<DashboardAgentLaunchRequest?> showDashboardAgentLaunchDialog(
  BuildContext context, {
  required WorkspaceListData data,
  required List<AgentProfileSummary> profiles,
}) async {
  final projectNames = {
    for (final project in data.projects) project.id: project.name,
  };
  final workspaces =
      data.workspaces
          .where(
            (workspace) =>
                !workspace.isArchived && workspace.status == 'active',
          )
          .toList()
        ..sort((a, b) {
          final project = (projectNames[a.projectId] ?? a.projectId).compareTo(
            projectNames[b.projectId] ?? b.projectId,
          );
          return project == 0 ? a.name.compareTo(b.name) : project;
        });
  if (workspaces.isEmpty || profiles.isEmpty) return null;

  String? workspaceId = workspaces.length == 1 ? workspaces.single.id : null;
  String? profileId = profiles.any((p) => p.id == data.defaultAgentProfileId)
      ? data.defaultAgentProfileId
      : profiles.length == 1
      ? profiles.single.id
      : null;
  // The dialog owns only ephemeral form input. The immutable request owns
  // retry identity once the user confirms it.
  String prompt = '';
  return showDialog<DashboardAgentLaunchRequest>(
    context: context,
    builder: (context) => StatefulBuilder(
      builder: (context, update) => AlertDialog(
        title: const MobileText('New Agent'),
        content: SingleChildScrollView(
          child: Column(
            mainAxisSize: .min,
            crossAxisAlignment: .stretch,
            children: [
              AleraDropdownField<String>(
                value: workspaceId,
                labelText: mobileText(context, 'Workspace'),
                hintText: mobileText(context, 'Select Workspace'),
                filterable: true,
                filterHintText: mobileText(context, 'Search Workspaces'),
                entries: [
                  for (final workspace in workspaces)
                    AleraDropdownFieldEntry(
                      value: workspace.id,
                      label:
                          '${projectNames[workspace.projectId] ?? workspace.projectId} / ${workspace.name}',
                    ),
                ],
                onChanged: (value) => update(() => workspaceId = value),
              ),
              const SizedBox(height: AleraTokens.space16),
              AleraDropdownField<String>(
                value: profileId,
                labelText: mobileText(context, 'Agent Profile'),
                hintText: mobileText(context, 'Select Agent Profile'),
                filterable: true,
                entries: [
                  for (final profile in profiles)
                    AleraDropdownFieldEntry(
                      value: profile.id,
                      label: profile.name,
                    ),
                ],
                onChanged: (value) => update(() => profileId = value),
              ),
              const SizedBox(height: AleraTokens.space16),
              TextField(
                minLines: 3,
                maxLines: 8,
                decoration: InputDecoration(
                  labelText: mobileText(context, 'Initial Prompt'),
                ),
                onChanged: (value) => update(() => prompt = value),
              ),
            ],
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(context).pop(),
            child: const MobileText('Cancel'),
          ),
          FilledButton(
            onPressed:
                workspaceId == null ||
                    profileId == null ||
                    prompt.trim().isEmpty
                ? null
                : () => Navigator.of(context).pop(
                    DashboardAgentLaunchRequest.create(
                      workspaceId: workspaceId!,
                      profileId: profileId!,
                      prompt: prompt,
                    ),
                  ),
            child: const MobileText('Launch'),
          ),
        ],
      ),
    ),
  );
}
