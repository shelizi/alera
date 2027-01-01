import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/features/external_agents/application/external_agents_controller.dart';
import 'package:alera/src/features/external_agents/domain/slack_connector.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_dialogs.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_fold.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_row.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_secret_row.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_words.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

final RegExp _channelId = RegExp(r'^[CG][A-Z0-9]{2,31}$');
final RegExp _memberId = RegExp(r'^[UW][A-Z0-9]{2,31}$');

const Map<String, String> _noticeLabels = <String, String>{
  'claimed': 'Work Claimed',
  'question': 'Answer Needed',
  'reported': 'Result Reported',
  'accepted': 'Work Accepted',
};

class const ExternalSlackGroup({
  super.key,
  required final ExternalAgentsController controller,

  /// The shared projects, by ID and name.
  required final List<({String id, String name})> projects,
}) extends StatefulWidget {
  @override
  State<ExternalSlackGroup> createState() => _ExternalSlackGroupState();
}

class _ExternalSlackGroupState extends State<ExternalSlackGroup> {
  late final TextEditingController _channel;
  late final TextEditingController _label;
  late final TextEditingController _member;
  Set<String>? _notices;
  Set<String>? _projects;
  String? _problem;
  late bool _open;

  /// What the fields were last filled from, and whether it had trouble.
  late SlackConnector _shown;
  late bool _troubled;

  SlackConnector get _saved =>
      widget.controller.slack ?? const SlackConnector();

  bool get _hasTrouble =>
      _saved.problem != null ||
      _saved.notifyProblem != null ||
      widget.controller.slackError != null;

  bool get _dirty {
    final saved = _saved;
    return _channel.text.trim() != saved.channelId ||
        _label.text.trim() != saved.channelLabel ||
        _member.text.trim() != saved.dotMemberId ||
        (_notices != null && !setEquals(_notices, saved.notices)) ||
        (_projects != null && !setEquals(_projects, saved.projects.toSet()));
  }

  @override
  void initState() {
    super.initState();
    _shown = _saved;
    _troubled = _hasTrouble;
    _open = _troubled;
    _channel = TextEditingController(text: _shown.channelId);
    _label = TextEditingController(text: _shown.channelLabel);
    _member = TextEditingController(text: _shown.dotMemberId);
  }

  @override
  void didUpdateWidget(ExternalSlackGroup oldWidget) {
    super.didUpdateWidget(oldWidget);
    final saved = _saved;
    // A field the user has not changed follows what is stored.
    void follow(TextEditingController field, String before, String now) {
      if (before != now && field.text.trim() == before) field.text = now;
    }

    follow(_channel, _shown.channelId, saved.channelId);
    follow(_label, _shown.channelLabel, saved.channelLabel);
    follow(_member, _shown.dotMemberId, saved.dotMemberId);
    _shown = saved;
    final troubled = _hasTrouble;
    if (troubled && !_troubled) _open = true;
    _troubled = troubled;
  }

  @override
  void dispose() {
    _channel.dispose();
    _label.dispose();
    _member.dispose();
    super.dispose();
  }

  Future<void> _switch(bool on) async {
    setState(() => _problem = null);
    if (!on) {
      // Stopping is sent at once, whatever else is still being edited.
      await widget.controller.turnOffSlack();
      return;
    }
    if (_dirty) {
      setState(() => _problem = 'Save your changes before turning it on.');
      return;
    }
    final saved = _saved;
    if (saved.channelId.isEmpty ||
        saved.dotMemberId.isEmpty ||
        !saved.hasUserToken) {
      setState(
        () => _problem = 'Save the channel ID and the member ID, and paste the user token, before turning it on.',
      );
      return;
    }
    final agreed = await confirmExternalChange(
      context,
      title: 'Turn On Slack Wake?',
      message: context.tr(
        'Alera will post fixed messages to this channel in your name when work waits for Dot.',
      ),
      confirmLabel: 'Turn On',
    );
    if (!agreed || !mounted) return;
    await widget.controller.saveSlack(_saved.copyWith(enabled: true));
  }

  Future<void> _save() async {
    final channel = _channel.text.trim();
    final member = _member.text.trim();
    final on = _saved.enabled;
    if ((channel.isNotEmpty && !_channelId.hasMatch(channel)) ||
        (member.isNotEmpty && !_memberId.hasMatch(member)) ||
        (on && (channel.isEmpty || member.isEmpty))) {
      setState(
        () => _problem = 'Enter a channel ID that starts with C or G, and the member ID of Dot, which starts with U.',
      );
      return;
    }
    setState(() => _problem = null);
    final projects = _projects ?? _saved.projects.toSet();
    if (on &&
        (channel != _saved.channelId ||
            member != _saved.dotMemberId ||
            projects.any((project) => !_saved.projects.contains(project)))) {
      final agreed = await confirmExternalChange(
        context,
        title: 'Change Where Alera Posts?',
        message: context.tr(
          'Slack wake is on. From now on Alera posts in your name with these settings.',
        ),
        confirmLabel: 'Save',
      );
      if (!agreed || !mounted) return;
    }
    final done = await widget.controller.saveSlack(
      _saved.copyWith(
        channelId: channel,
        channelLabel: _label.text.trim(),
        dotMemberId: member,
        notices: _notices ?? _saved.notices,
        projects: projects.toList(),
      ),
    );
    if (done && mounted) {
      setState(() {
        _notices = null;
        _projects = null;
      });
    }
  }

  Widget _field(String id, String label, TextEditingController controller) =>
      TextField(
        key: ValueKey('external-slack-$id'),
        controller: controller,
        onChanged: (_) => setState(() {}),
        decoration: InputDecoration(labelText: context.tr(label)),
      );

  @override
  Widget build(BuildContext context) {
    final controller = widget.controller;
    final saved = _saved;
    final notices = _notices ?? saved.notices;
    final projects = _projects ?? saved.projects.toSet();
    final served = widget.projects.any((each) => projects.contains(each.id));
    final configured =
        saved.saved && saved.hasUserToken && saved.channelId.isNotEmpty;
    return ExternalFold(
      id: 'slack',
      title: 'Slack Wake And Notices',
      badge: controller.slack == null
          ? null
          : saved.enabled
          ? 'Turned On'
          : saved.problem != null || configured
          ? 'Turned Off'
          : 'Not Set Up',
      open: _open,
      onToggle: () => setState(() => _open = !_open),
      details: <Widget>[
        ExternalNote(
          context.tr(
            'This token can post messages as you. Alera only posts fixed messages to the channel below. To revoke it, remove the app in Slack.',
          ),
        ),
        if (controller.slackError case final failure?) ...<Widget>[
          ExternalNote(
            '${context.tr('The Slack settings could not be read.')} '
            '${externalReason(context, failure.toString())}',
            color: AleraTokens.error,
          ),
          TextButton(
            key: const ValueKey('external-slack-retry'),
            onPressed: controller.refreshSlack,
            child: Text(context.tr('Try Again')),
          ),
        ],
      ],
      children: controller.slack == null
          ? const <Widget>[]
          : <Widget>[
              ExternalRow(
                title: context.tr('Wake Dot Through Slack'),
                details: <Widget>[
                  if (saved.problem case final problem?)
                    ExternalNote(
                      slackProblem(context, problem),
                      color: AleraTokens.error,
                    ),
                  if (saved.notifyProblem case final problem?)
                    ExternalNote(
                      slackProblem(context, problem),
                      color: AleraTokens.warning,
                    ),
                  ExternalNote(
                    context.tr(
                      'Work that already waited before you turn this on is not woken. Use Dispatch Now on its card.',
                    ),
                  ),
                ],
                controls: <Widget>[
                  Switch(
                    key: const ValueKey('external-slack-enabled'),
                    value: saved.enabled,
                    // Turning it off does not wait for another request.
                    onChanged:
                        controller.turningOff ||
                            (controller.busy && !saved.enabled)
                        ? null
                        : _switch,
                  ),
                ],
              ),
              Padding(
                padding: const EdgeInsets.all(AleraTokens.space16),
                child: Column(
                  crossAxisAlignment: .stretch,
                  children: <Widget>[
                    _field('channel', 'Channel ID', _channel),
                    const SizedBox(height: AleraTokens.space8),
                    _field('label', 'Channel Name', _label),
                    const SizedBox(height: AleraTokens.space8),
                    _field('member', 'Member ID Of Dot', _member),
                    const SizedBox(height: AleraTokens.space12),
                    Text(context.tr('Projects To Wake For')),
                    const SizedBox(height: AleraTokens.space4),
                    ExternalNote(
                      context.tr(
                        !served
                            ? 'No project is chosen, so Slack serves no work at all.'
                            : 'Only work in these projects wakes Dot and sends notices.',
                      ),
                      color: served ? null : AleraTokens.warning,
                    ),
                    for (final project in widget.projects)
                      Row(
                        children: <Widget>[
                          Checkbox(
                            key: ValueKey(
                              'external-slack-project-${project.id}',
                            ),
                            value: projects.contains(project.id),
                            onChanged: (value) => setState(
                              () => _projects = <String>{
                                for (final each in projects)
                                  if (each != project.id) each,
                                if (value == true) project.id,
                              },
                            ),
                          ),
                          const SizedBox(width: AleraTokens.space8),
                          Expanded(child: Text(project.name)),
                        ],
                      ),
                    const SizedBox(height: AleraTokens.space12),
                    Text(context.tr('Notices')),
                    const SizedBox(height: AleraTokens.space4),
                    ExternalNote(
                      context.tr(
                        'Notices need a webhook address. They carry only the work number and a fixed sentence.',
                      ),
                    ),
                    for (final kind in slackNoticeKinds)
                      Row(
                        children: <Widget>[
                          Checkbox(
                            value: notices.contains(kind),
                            onChanged: (value) => setState(
                              () => _notices = <String>{
                                for (final each in notices)
                                  if (each != kind) each,
                                if (value == true) kind,
                              },
                            ),
                          ),
                          const SizedBox(width: AleraTokens.space8),
                          Expanded(
                            child: Text(context.tr(_noticeLabels[kind]!)),
                          ),
                        ],
                      ),
                    if (_problem case final problem?)
                      ExternalNote(
                        context.tr(problem),
                        color: AleraTokens.error,
                      ),
                    if (_dirty)
                      ExternalNote(
                        context.tr('Not saved yet.'),
                        color: AleraTokens.warning,
                      ),
                    const SizedBox(height: AleraTokens.space8),
                    Wrap(
                      spacing: AleraTokens.space8,
                      runSpacing: AleraTokens.space8,
                      children: <Widget>[
                        FilledButton(
                          key: const ValueKey('external-slack-save'),
                          onPressed: controller.busy || controller.turningOff
                              ? null
                              : _save,
                          child: Text(context.tr('Save Slack Settings')),
                        ),
                        OutlinedButton(
                          onPressed:
                              controller.busy ||
                                  !saved.saved ||
                                  !saved.hasUserToken
                              ? null
                              : controller.testSlack,
                          child: Text(context.tr('Send Test Message')),
                        ),
                      ],
                    ),
                    if (controller.testResult case final result?)
                      ExternalNote(
                        result.isEmpty
                            ? context.tr('The test message was sent.')
                            : slackProblem(context, result),
                        color: result.isEmpty
                            ? AleraTokens.success
                            : AleraTokens.error,
                      ),
                  ],
                ),
              ),
              ExternalSecretRow(
                controller: controller,
                secret: 'userToken',
                title: 'User Token',
                prefix: 'xoxp-',
                isSet: saved.hasUserToken,
                enabled: saved.saved,
              ),
              ExternalSecretRow(
                controller: controller,
                secret: 'webhook',
                title: 'Webhook Address',
                prefix: 'https://hooks.slack.com/services/',
                isSet: saved.hasWebhook,
                enabled: saved.saved,
              ),
            ],
    );
  }
}
