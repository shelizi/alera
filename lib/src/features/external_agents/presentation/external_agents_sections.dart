import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/badges/alera_badge.dart';
import 'package:alera/src/design_system/forms/alera_dropdown_field.dart';
import 'package:alera/src/design_system/layout/alera_settings_group.dart';
import 'package:alera/src/features/external_agents/application/external_agents_controller.dart';
import 'package:alera/src/features/external_agents/domain/external_access.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_dialogs.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_row.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_words.dart';
import 'package:flutter/material.dart';

class const ExternalPendingGroup({
  super.key,
  required final ExternalAgentsController controller,
}) extends StatelessWidget {
  Future<void> _confirm(
    BuildContext context,
    ExternalPendingGrant grant,
  ) async {
    final choice = await chooseExternalGrant(
      context,
      grant: grant,
      agents: controller.access?.activeAgents ?? const [],
    );
    if (choice == null) return;
    await controller.confirmGrant(
      grantId: grant.grantId,
      canWrite: choice.canWrite,
      agentId: choice.agentId,
      displayName: choice.displayName,
    );
  }

  Future<void> _reject(BuildContext context, ExternalPendingGrant grant) async {
    final agreed = await confirmExternalChange(
      context,
      title: 'Refuse Connection?',
      message: context.tr(
        'This connection cannot be used any more. To try again, connect again from the other service.',
      ),
      confirmLabel: 'Refuse',
      destructive: true,
    );
    if (agreed) await controller.revokeGrant(grant.grantId);
  }

  @override
  Widget build(BuildContext context) {
    final grants = controller.access?.pendingGrants ?? const [];
    return AleraSettingsGroup(
      title: 'Waiting For Confirmation',
      children: <Widget>[
        if (grants.isEmpty)
          ExternalRow(title: context.tr('No connection is waiting.')),
        for (final grant in grants)
          ExternalRow(
            title: grant.clientName,
            details: <Widget>[
              ExternalNote(
                context.trTemplate('First seen {time}', <String, String>{
                  'time': externalTime(context, grant.firstSeenAt),
                }),
              ),
              if (grant.wantsWrite)
                ExternalNote(context.tr('It asks to change files.')),
            ],
            controls: <Widget>[
              TextButton(
                onPressed: controller.busy
                    ? null
                    : () => _reject(context, grant),
                child: Text(context.tr('Refuse')),
              ),
              FilledButton(
                key: ValueKey('external-confirm-${grant.grantId}'),
                onPressed: controller.busy
                    ? null
                    : () => _confirm(context, grant),
                child: Text(context.tr('Review')),
              ),
            ],
          ),
      ],
    );
  }
}

class const ExternalConnectedGroup({
  super.key,
  required final ExternalAgentsController controller,
  required final bool useSubagents,
}) extends StatelessWidget {
  Future<void> _access(
    BuildContext context,
    ExternalAgentRecord agent,
    bool canWrite,
  ) async {
    if (canWrite == agent.canWrite) return;
    if (canWrite) {
      final agreed = await confirmExternalChange(
        context,
        title: 'Let It Change Files?',
        message:
            '${context.trTemplate('"{name}" will be able to change and commit files in the projects shared for writing.', <String, String>{'name': agent.displayName})} ${context.tr(externalPasswordWarning)}',
        confirmLabel: 'Allow Changes',
        destructive: true,
      );
      if (!agreed) return;
    }
    await controller.updateAgent(agent.agentId, canWrite: canWrite);
  }

  Future<void> _commands(
    BuildContext context,
    ExternalAgentRecord agent,
    bool allow,
  ) async {
    if (allow == agent.allowCommands) return;
    if (allow) {
      final agreed = await confirmExternalChange(
        context,
        title: 'Let It Run Commands?',
        message:
            '${context.trTemplate('"{name}" will be able to run any program on this computer, in the projects that allow commands.', <String, String>{'name': agent.displayName})} ${context.tr(externalCommandWarning)}',
        confirmLabel: 'Allow Commands',
        destructive: true,
      );
      if (!agreed) return;
    }
    await controller.updateAgent(agent.agentId, allowCommands: allow);
  }

  Future<void> _concurrent(
    BuildContext context,
    ExternalAgentRecord agent,
    int most,
  ) async {
    if (most == agent.maxConcurrent) return;
    if (most > agent.maxConcurrent) {
      final agreed = await confirmExternalChange(
        context,
        title: 'Allow More Work At Once?',
        message: context.tr(
          'It can work on more items at the same time, which uses more of your quota with that service and gives you more to check.',
        ),
        confirmLabel: 'Allow',
      );
      if (!agreed) return;
    }
    await controller.updateAgent(agent.agentId, maxConcurrent: most);
  }

  Future<void> _revoke(BuildContext context, ExternalAgentRecord agent) async {
    final agreed = await confirmExternalChange(
      context,
      title: 'Revoke This Agent?',
      message: context.trTemplate(
        '"{name}" loses access right away, including the work it is doing. Files already changed stay in their worktrees.',
        <String, String>{'name': agent.displayName},
      ),
      confirmLabel: 'Revoke',
      destructive: true,
    );
    if (agreed) await controller.revokeAgent(agent.agentId);
  }

  @override
  Widget build(BuildContext context) {
    final agents = controller.access?.agents ?? const [];
    return AleraSettingsGroup(
      // Not "Connected": one whose grant ended stays listed to be reconnected.
      title: 'Added Agents',
      children: <Widget>[
        if (agents.isEmpty)
          ExternalRow(title: context.tr('No external Agent is connected.')),
        for (final agent in agents)
          ExternalRow(
            title: agent.displayName,
            details: <Widget>[
              // The Host keeps no time once a grant ended.
              if (agent.grantId != null || agent.lastSeenAt != null)
                ExternalNote(
                  context.trTemplate('Last connected: {time}', <String, String>{
                    'time': externalTime(context, agent.lastSeenAt),
                  }),
                ),
              if (!agent.revoked && agent.grantId == null)
                ExternalNote(
                  context.tr(
                    'Not connected. Connect it again from the other service.',
                  ),
                  color: AleraTokens.warning,
                ),
              if (!agent.revoked && !useSubagents)
                ExternalNote(
                  context.tr(
                    'One item at once, because Dot may not start subagents.',
                  ),
                ),
            ],
            controls: agent.revoked
                ? <Widget>[AleraBadge(label: context.tr('Revoked'))]
                : <Widget>[
                    SizedBox(
                      width: 170,
                      child: AleraDropdownField<bool>(
                        key: ValueKey('external-access-${agent.agentId}'),
                        value: agent.canWrite,
                        enabled: !controller.busy,
                        entries: const <AleraDropdownFieldEntry<bool>>[
                          AleraDropdownFieldEntry<bool>(
                            value: false,
                            label: 'Read Only',
                          ),
                          AleraDropdownFieldEntry<bool>(
                            value: true,
                            label: 'Read And Write',
                          ),
                        ],
                        onChanged: (value) => _access(context, agent, value),
                      ),
                    ),
                    if (agent.canWrite)
                      SizedBox(
                        width: 170,
                        child: AleraDropdownField<bool>(
                          key: ValueKey('external-commands-${agent.agentId}'),
                          value: agent.allowCommands,
                          enabled: !controller.busy,
                          entries: const <AleraDropdownFieldEntry<bool>>[
                            AleraDropdownFieldEntry<bool>(
                              value: false,
                              label: 'No Commands',
                            ),
                            AleraDropdownFieldEntry<bool>(
                              value: true,
                              label: 'Run Commands',
                            ),
                          ],
                          onChanged: (value) =>
                              _commands(context, agent, value),
                        ),
                      ),
                    SizedBox(
                      width: 150,
                      child: AleraDropdownField<int>(
                        key: ValueKey('external-concurrent-${agent.agentId}'),
                        value: useSubagents ? agent.maxConcurrent : 1,
                        enabled: !controller.busy && useSubagents,
                        entries: <AleraDropdownFieldEntry<int>>[
                          for (var most = 1; most <= 4; most++)
                            AleraDropdownFieldEntry<int>(
                              value: most,
                              label: context.trTemplate(
                                '{count} At Once',
                                <String, String>{'count': '$most'},
                              ),
                              localizeLabel: false,
                            ),
                        ],
                        onChanged: (value) =>
                            _concurrent(context, agent, value),
                      ),
                    ),
                    TextButton(
                      key: ValueKey('external-revoke-${agent.agentId}'),
                      style: TextButton.styleFrom(
                        foregroundColor: AleraTokens.error,
                      ),
                      onPressed: controller.busy
                          ? null
                          : () => _revoke(context, agent),
                      child: Text(context.tr('Revoke')),
                    ),
                  ],
          ),
      ],
    );
  }
}

enum _Sharing { none, read, write }

class const ExternalProjectsGroup({
  super.key,
  required final ExternalAgentsController controller,
  required final List<({String id, String name})> projects,
}) extends StatelessWidget {
  Future<void> _share(
    BuildContext context,
    String id,
    String name,
    _Sharing from,
    _Sharing to,
  ) async {
    if (from == to) return;
    // Narrowing writing to reading needs no question.
    if (to == _Sharing.none) {
      final agreed = await confirmExternalChange(
        context,
        title: 'Stop Sharing This Project?',
        message: context.trTemplate(
          'External Agents can no longer reach "{name}", including work they are doing in it.',
          <String, String>{'name': name},
        ),
        confirmLabel: 'Stop Sharing',
        destructive: true,
      );
      if (!agreed) return;
    } else if (to.index > from.index) {
      final write = to == _Sharing.write;
      final what = context.trTemplate(
        write
            ? 'External Agents will be able to read, change and commit files of "{name}".'
            : 'External Agents will be able to read the code of "{name}", and it is sent to their service.',
        <String, String>{'name': name},
      );
      final agreed = await confirmExternalChange(
        context,
        title: write ? 'Let Them Change This Project?' : 'Share This Project?',
        message: write ? '$what ${context.tr(externalPasswordWarning)}' : what,
        confirmLabel: write ? 'Allow Changes' : 'Share',
        destructive: true,
      );
      if (!agreed) return;
    }
    await controller.setProject(
      id,
      allowWrite: to == _Sharing.none ? null : to == _Sharing.write,
      // Kept while writing stays, and never given by changing the sharing.
      allowCommands: controller.access?.project(id)?.allowCommands ?? false,
    );
  }

  Future<void> _commands(
    BuildContext context,
    String id,
    String name,
    bool allow,
  ) async {
    if (allow) {
      final what = context.trTemplate(
        'External Agents that may run commands will be able to run them for work in "{name}".',
        <String, String>{'name': name},
      );
      final agreed = await confirmExternalChange(
        context,
        title: 'Allow Commands In This Project?',
        message: '$what ${context.tr(externalCommandWarning)}',
        confirmLabel: 'Allow Commands',
        destructive: true,
      );
      if (!agreed) return;
    }
    await controller.setProject(id, allowWrite: true, allowCommands: allow);
  }

  @override
  Widget build(BuildContext context) {
    final access = controller.access!;
    final known = <String>{for (final project in projects) project.id};
    bool listed(String id) =>
        access.project(id) != null || controller.refused.containsKey(id);
    // Only what is shared or was refused. A project that is gone is still
    // listed, so it can be removed.
    final shown = <({String id, String name})>[
      for (final project in projects)
        if (listed(project.id)) project,
      for (final shared in access.projects)
        if (!known.contains(shared.projectId))
          (id: shared.projectId, name: shared.projectId),
    ];
    final others = <({String id, String name})>[
      for (final project in projects)
        if (!listed(project.id)) project,
    ];
    return AleraSettingsGroup(
      title: 'Shared Projects',
      description: 'No project is shared until you choose it here.',
      children: <Widget>[
        ExternalRow(
          title: context.trTemplate('Shared: {count}', <String, String>{
            'count': '${access.projects.length}',
          }),
          details: <Widget>[
            if (projects.isEmpty && shown.isEmpty)
              ExternalNote(context.tr('No projects found.')),
          ],
          controls: <Widget>[
            if (others.isNotEmpty)
              SizedBox(
                width: 220,
                child: AleraDropdownField<String>(
                  key: const ValueKey('external-project-add'),
                  value: '',
                  enabled: !controller.busy,
                  entries: <AleraDropdownFieldEntry<String>>[
                    const AleraDropdownFieldEntry<String>(
                      value: '',
                      label: 'Share A Project',
                    ),
                    for (final project in others)
                      AleraDropdownFieldEntry<String>(
                        value: project.id,
                        label: project.name,
                        localizeLabel: false,
                      ),
                  ],
                  // It starts read only. Writing is asked for on its row.
                  onChanged: (id) {
                    for (final project in others) {
                      if (project.id == id) {
                        _share(
                          context,
                          project.id,
                          project.name,
                          _Sharing.none,
                          _Sharing.read,
                        );
                      }
                    }
                  },
                ),
              ),
          ],
        ),
        for (final project in shown)
          _row(context, project, access.project(project.id)),
      ],
    );
  }

  Widget _row(
    BuildContext context,
    ({String id, String name}) project,
    ExternalSharedProject? shared,
  ) {
    final sharing = shared == null
        ? _Sharing.none
        : shared.allowWrite
        ? _Sharing.write
        : _Sharing.read;
    final reason = shared?.blockedReason ?? controller.refused[project.id];
    return ExternalRow(
      title: project.name,
      details: <Widget>[
        if (reason != null)
          ExternalNote(
            context.trTemplate('Blocked: {reason}', <String, String>{
              'reason': externalReason(context, reason),
            }),
            color: AleraTokens.error,
          ),
      ],
      controls: <Widget>[
        if (sharing == _Sharing.write)
          SizedBox(
            width: 170,
            child: AleraDropdownField<bool>(
              key: ValueKey('external-project-commands-${project.id}'),
              value: shared!.allowCommands,
              enabled: !controller.busy,
              entries: const <AleraDropdownFieldEntry<bool>>[
                AleraDropdownFieldEntry<bool>(
                  value: false,
                  label: 'No Commands',
                ),
                AleraDropdownFieldEntry<bool>(
                  value: true,
                  label: 'Run Commands',
                ),
              ],
              onChanged: (value) {
                if (value != shared.allowCommands) {
                  _commands(context, project.id, project.name, value);
                }
              },
            ),
          ),
        SizedBox(
          width: 170,
          child: AleraDropdownField<_Sharing>(
            key: ValueKey('external-project-${project.id}'),
            value: sharing,
            enabled: !controller.busy,
            entries: const <AleraDropdownFieldEntry<_Sharing>>[
              AleraDropdownFieldEntry<_Sharing>(
                value: _Sharing.none,
                label: 'Not Shared',
              ),
              AleraDropdownFieldEntry<_Sharing>(
                value: _Sharing.read,
                label: 'Read Only',
              ),
              AleraDropdownFieldEntry<_Sharing>(
                value: _Sharing.write,
                label: 'Read And Write',
              ),
            ],
            onChanged: (value) =>
                _share(context, project.id, project.name, sharing, value),
          ),
        ),
      ],
    );
  }
}
