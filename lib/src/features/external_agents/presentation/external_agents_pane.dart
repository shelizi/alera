import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/layout/alera_settings_group.dart';
import 'package:alera/src/features/external_agents/application/external_agents_controller.dart';
import 'package:alera/src/features/external_agents/domain/external_access.dart';
import 'package:alera/src/features/external_agents/infra/runtime_external_agents_repository.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_advanced.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_dialogs.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_row.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_sections.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_slack.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_texts.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_words.dart';
import 'package:alera/src/features/projects/application/project_providers.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

class const ExternalAgentsSettingsPane({
  super.key,
  final Map<String, GlobalKey> groupKeys = const <String, GlobalKey>{},
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<ExternalAgentsSettingsPane> createState() =>
      _ExternalAgentsSettingsPaneState();
}

class _ExternalAgentsSettingsPaneState
    extends ConsumerState<ExternalAgentsSettingsPane> {
  late final ExternalAgentsController _controller;

  /// Used where the Host has no connector to keep it.
  bool _useSubagents = true;

  @override
  void initState() {
    super.initState();
    _controller = ExternalAgentsController(
      RuntimeExternalAgentsRepository(ref.read(runtimeHostClientProvider)),
    );
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  Future<void> _toggle(bool enabled) async {
    if (enabled) {
      final agreed = await confirmExternalChange(
        context,
        title: 'Let External Agents Connect?',
        message: context.tr(
          'Agents outside this computer, such as Dot, will be able to read the code of the projects you share, and it is sent to their service. You still confirm each connection.',
        ),
        confirmLabel: 'Turn On',
        destructive: true,
      );
      if (!agreed || !mounted) return;
    }
    await _controller.setEnabled(enabled);
  }

  /// Kept by the connector, which is stored turned off if there is none yet.
  void _setSubagents(bool value) {
    final slack = _controller.slack;
    if (slack == null) {
      setState(() => _useSubagents = value);
    } else {
      _controller.saveSlack(slack.copyWith(useSubagents: value));
    }
  }

  /// Keyed, so that an error above does not throw away what is being typed.
  Widget _keyed(String id, Widget child) => Padding(
    key: ValueKey('external-block-$id'),
    padding: const EdgeInsets.only(bottom: AleraTokens.space16),
    child: KeyedSubtree(key: widget.groupKeys[id], child: child),
  );

  Widget _master(ExternalAccess access) {
    final relayDown = access.enabled && access.relayState != 'connected';
    return AleraSettingsGroup(
      title: 'External Agents',
      description: 'Let an Agent outside this computer, such as Dot, read and change the projects you share.',
      children: <Widget>[
        ExternalRow(
          title: context.tr('Allow External Agents'),
          details: <Widget>[
            ExternalNote(
              context.tr(
                access.enabled
                    ? 'Only the projects you share below can be reached.'
                    : 'Off. Nothing on this computer can be reached from outside.',
              ),
            ),
            if (relayDown)
              ExternalNote(
                context.tr(
                  'The cloud connection is not ready, so they cannot connect for now.',
                ),
                color: AleraTokens.warning,
              ),
          ],
          controls: <Widget>[
            Switch(
              key: const ValueKey('external-agents-enabled'),
              value: access.enabled,
              onChanged: _controller.busy ? null : _toggle,
            ),
          ],
        ),
      ],
    );
  }

  Widget _content(BuildContext context) {
    final access = _controller.access;
    if (access == null) {
      if (_controller.loadError case final failure?) {
        return Column(
          mainAxisSize: .min,
          children: <Widget>[
            Text(externalReason(context, failure.toString())),
            TextButton(
              onPressed: _controller.refresh,
              child: Text(context.tr('Try Again')),
            ),
          ],
        );
      }
      return const Center(child: CircularProgressIndicator());
    }
    final projects = ref.watch(projectListProvider).value ?? const [];
    final useSubagents = _controller.slack?.useSubagents ?? _useSubagents;
    return SingleChildScrollView(
      child: Column(
        crossAxisAlignment: .stretch,
        children: <Widget>[
          if (_controller.error case final failure?)
            Padding(
              key: const ValueKey('external-error'),
              padding: const EdgeInsets.only(bottom: AleraTokens.space12),
              child: ExternalNote(
                externalReason(context, failure.toString()),
                color: AleraTokens.error,
              ),
            ),
          _keyed('external', _master(access)),
          if (access.enabled) ...<Widget>[
            _keyed('pending', ExternalPendingGroup(controller: _controller)),
            _keyed(
              'agents',
              ExternalConnectedGroup(
                controller: _controller,
                useSubagents: useSubagents,
              ),
            ),
            _keyed(
              'projects',
              ExternalProjectsGroup(
                controller: _controller,
                projects: <({String id, String name})>[
                  for (final project in projects)
                    (id: project.id, name: project.name),
                ],
              ),
            ),
            _keyed(
              'texts',
              ExternalTextsGroup(
                useSubagents: useSubagents,
                channelName: _controller.slack?.channelLabel ?? '',
                onUseSubagents:
                    _controller.busy ||
                        _controller.turningOff ||
                        (_controller.slack == null &&
                            _controller.slackError != null)
                    ? null
                    : _setSubagents,
              ),
            ),
            if (_controller.slack != null || _controller.slackError != null)
              _keyed(
                'slack',
                ExternalSlackGroup(
                  controller: _controller,
                  projects: <({String id, String name})>[
                    for (final project in projects)
                      if (access.project(project.id) != null)
                        (id: project.id, name: project.name),
                  ],
                ),
              ),
            _keyed('advanced', ExternalAdvancedGroup(controller: _controller)),
          ],
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _controller,
    builder: (context, _) => _content(context),
  );
}
