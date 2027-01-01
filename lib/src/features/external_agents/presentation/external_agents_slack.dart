import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/layout/alera_settings_group.dart';
import 'package:alera/src/features/external_agents/application/external_agents_controller.dart';
import 'package:alera/src/features/external_agents/domain/slack_connector.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_dialogs.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_row.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_words.dart';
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
  bool? _enabled;
  Set<String>? _notices;
  Set<String>? _projects;
  String? _problem;

  SlackConnector get _saved =>
      widget.controller.slack ?? const SlackConnector();

  @override
  void initState() {
    super.initState();
    _channel = TextEditingController(text: _saved.channelId);
    _label = TextEditingController(text: _saved.channelLabel);
    _member = TextEditingController(text: _saved.dotMemberId);
  }

  @override
  void dispose() {
    _channel.dispose();
    _label.dispose();
    _member.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    final channel = _channel.text.trim();
    final member = _member.text.trim();
    final enabled = _enabled ?? _saved.enabled;
    if ((channel.isNotEmpty && !_channelId.hasMatch(channel)) ||
        (member.isNotEmpty && !_memberId.hasMatch(member)) ||
        (enabled && (channel.isEmpty || member.isEmpty))) {
      setState(
        () => _problem = 'Enter a channel ID that starts with C or G, and the member ID of Dot, which starts with U.',
      );
      return;
    }
    if (enabled && !_saved.hasUserToken) {
      setState(() => _problem = 'Paste the user token before turning it on.');
      return;
    }
    final projects = _projects ?? _saved.projects.toSet();
    final widens =
        !_saved.enabled ||
        projects.any((project) => !_saved.projects.contains(project));
    setState(() => _problem = null);
    if (enabled && widens) {
      final agreed = await confirmExternalChange(
        context,
        title: 'Turn On Slack Wake?',
        message: context.tr(
          'Alera will post fixed messages to this channel in your name when work waits for Dot.',
        ),
        confirmLabel: 'Turn On',
      );
      if (!agreed || !mounted) return;
    }
    final done = await widget.controller.saveSlack(
      _saved.copyWith(
        enabled: enabled,
        channelId: channel,
        channelLabel: _label.text.trim(),
        dotMemberId: member,
        notices: _notices ?? _saved.notices,
        projects: projects.toList(),
      ),
    );
    if (done && mounted) {
      setState(() {
        _enabled = null;
        _notices = null;
        _projects = null;
      });
    }
  }

  Widget _field(String id, String label, TextEditingController controller) =>
      TextField(
        key: ValueKey('external-slack-$id'),
        controller: controller,
        decoration: InputDecoration(labelText: context.tr(label)),
      );

  @override
  Widget build(BuildContext context) {
    final controller = widget.controller;
    final saved = _saved;
    final notices = _notices ?? saved.notices;
    final projects = _projects ?? saved.projects.toSet();
    return AleraSettingsGroup(
      title: 'Slack Wake And Notices',
      description: 'This token can post messages as you. Alera only posts fixed messages to the channel below. To revoke it, remove the app in Slack.',
      children: <Widget>[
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
              value: _enabled ?? saved.enabled,
              onChanged: (value) => setState(() => _enabled = value),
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
                  projects.isEmpty
                      ? 'No project is chosen, so Slack serves no work at all.'
                      : 'Only work in these projects wakes Dot and sends notices.',
                ),
                color: projects.isEmpty ? AleraTokens.warning : null,
              ),
              for (final project in widget.projects)
                Row(
                  children: <Widget>[
                    Checkbox(
                      key: ValueKey('external-slack-project-${project.id}'),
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
                    Expanded(child: Text(context.tr(_noticeLabels[kind]!))),
                  ],
                ),
              if (_problem case final problem?)
                ExternalNote(context.tr(problem), color: AleraTokens.error),
              const SizedBox(height: AleraTokens.space8),
              Wrap(
                spacing: AleraTokens.space8,
                runSpacing: AleraTokens.space8,
                children: <Widget>[
                  FilledButton(
                    key: const ValueKey('external-slack-save'),
                    onPressed: controller.busy ? null : _save,
                    child: Text(context.tr('Save Slack Settings')),
                  ),
                  OutlinedButton(
                    onPressed:
                        controller.busy || !saved.saved || !saved.hasUserToken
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
        _SecretRow(
          controller: controller,
          secret: 'userToken',
          title: 'User Token',
          prefix: 'xoxp-',
          isSet: saved.hasUserToken,
          enabled: saved.saved,
        ),
        _SecretRow(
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

/// A secret can only be pasted or replaced. It is never shown again.
class const _SecretRow({
  required final ExternalAgentsController controller,
  required final String secret,
  required final String title,
  required final String prefix,
  required final bool isSet,
  required final bool enabled,
}) extends StatefulWidget {
  @override
  State<_SecretRow> createState() => _SecretRowState();
}

class _SecretRowState extends State<_SecretRow> {
  final TextEditingController _value = TextEditingController();
  String? _problem;

  @override
  void dispose() {
    _value.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    final value = _value.text.trim();
    if (!value.startsWith(widget.prefix)) {
      setState(() => _problem = 'This does not look like the right value.');
      return;
    }
    final done = await widget.controller.setSecret(widget.secret, value);
    if (!mounted) return;
    if (done) _value.clear();
    setState(() => _problem = done ? null : 'It could not be saved.');
  }

  @override
  Widget build(BuildContext context) => ExternalRow(
    title: context.tr(widget.title),
    details: <Widget>[
      ExternalNote(
        context.tr(
          !widget.enabled
              ? 'Save the Slack settings first.'
              : widget.isSet
              ? 'Saved. It is not shown again.'
              : 'Not set.',
        ),
      ),
      if (_problem case final problem?)
        ExternalNote(context.tr(problem), color: AleraTokens.error),
    ],
    controls: <Widget>[
      SizedBox(
        width: 220,
        child: TextField(
          key: ValueKey('external-slack-${widget.secret}'),
          controller: _value,
          enabled: widget.enabled,
          obscureText: true,
          enableSuggestions: false,
          autocorrect: false,
        ),
      ),
      OutlinedButton(
        key: ValueKey('external-slack-save-${widget.secret}'),
        onPressed: widget.enabled ? _save : null,
        child: Text(context.tr(widget.isSet ? 'Replace' : 'Save')),
      ),
    ],
  );
}
