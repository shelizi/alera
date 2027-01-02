import 'dart:async';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/background_notices/application/background_notice_providers.dart';
import 'package:alera_mobile/src/features/background_notices/application/background_notices.dart';
import 'package:alera_mobile/src/features/background_notices/domain/background_notice_settings.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

/// What this phone tells its user while Alera is in the background.
class BackgroundNoticesScreen extends ConsumerStatefulWidget {
  const BackgroundNoticesScreen({super.key});

  @override
  ConsumerState<BackgroundNoticesScreen> createState() =>
      _BackgroundNoticesScreenState();
}

class _BackgroundNoticesScreenState
    extends ConsumerState<BackgroundNoticesScreen> {
  late final AppLifecycleListener _lifecycle;
  bool _busy = false;

  /// Null until the phone answered.
  bool? _unrestricted;

  @override
  void initState() {
    super.initState();
    // The user comes back from the settings of the phone.
    _lifecycle = AppLifecycleListener(onResume: _readBattery);
    unawaited(_readBattery());
  }

  @override
  void dispose() {
    _lifecycle.dispose();
    super.dispose();
  }

  Future<void> _readBattery() async {
    final value = await ref
        .read(noticeConnectionServiceProvider)
        .isUnrestricted();
    if (mounted) setState(() => _unrestricted = value);
  }

  void _say(String message) =>
      ScaffoldMessenger.of(context)
          .showSnackBar(SnackBar(content: MobileText(message)));

  Future<void> _change(Future<void> Function(BackgroundNotices) action) async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      await action(ref.read(backgroundNoticesProvider.notifier));
    } on Object catch (error, stackTrace) {
      Logger('BackgroundNoticesScreen')
          .warning('could not change background notices', error, stackTrace);
      if (mounted) _say('Could not save. Try again.');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _turn(bool on) => _change((notices) async {
    if (!on) return notices.disable();
    final result = await notices.enable();
    if (!mounted) return;
    switch (result) {
      case .started:
        await _readBattery();
      case .notPermitted:
        _say(
          'Allow notifications for Alera in the settings of the phone first.',
        );
      case .failed:
        _say('The phone did not allow the background connection.');
    }
  });

  Future<void> _askBattery() async {
    final opened = await ref
        .read(noticeConnectionServiceProvider)
        .askUnrestricted();
    if (!opened && mounted) {
      _say('Open the battery settings of the phone and choose Alera there.');
    }
  }

  Widget _choice(
    String title,
    String subtitle, {
    required bool value,
    required BackgroundNoticeSettings Function(bool value) change,
  }) => SwitchListTile(
    title: MobileText(title),
    subtitle: MobileText(subtitle),
    value: value,
    onChanged: _busy
        ? null
        : (next) => _change((notices) => notices.choose(change(next))),
  );

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: AleraTokens.foregroundMuted,
    );
    final state = ref.watch(backgroundNoticesProvider);
    final notices = state.value;
    final staysConnected = ref
        .watch(noticeConnectionServiceProvider)
        .staysConnected;
    return Scaffold(
      appBar: AppBar(
        title: MobileText(
          staysConnected ? 'Background Notifications' : 'Notifications',
        ),
      ),
      body: SafeArea(
        child: notices == null
            ? Center(
                child: state.hasError
                    ? const MobileText('Settings unavailable')
                    : const CircularProgressIndicator(),
              )
            : ListView(
                padding: AleraTokens.pagePadding,
                children: [
                  Card(
                    child: SwitchListTile(
                      title: MobileText(
                        staysConnected ? 'Stay Connected' : 'Notify Me',
                      ),
                      subtitle: MobileText(
                        staysConnected
                            ? 'Alera keeps a connection to your computers and tells you what happened in the group chat, also after a restart of the phone.'
                            : 'Alera tells you what happened in the group chat while it is open, and what you missed when you come back.',
                      ),
                      value: notices.settings.enabled,
                      onChanged: _busy ? null : _turn,
                    ),
                  ),
                  if (!staysConnected) ...[
                    const SizedBox(height: AleraTokens.spaceSm),
                    MobileText(
                      'iOS suspends Alera shortly after you leave it, so nothing arrives while it stays closed. Push notifications need a paid Apple developer account, which this build does not have.',
                      style: muted,
                    ),
                  ],
                  if (notices.settings.enabled) ...[
                    const SizedBox(height: AleraTokens.spaceXl),
                    MobileText('Computers', style: theme.textTheme.titleMedium),
                    const SizedBox(height: AleraTokens.spaceSm),
                    Card(
                      child: Column(
                        children: [
                          if (notices.hosts.isEmpty)
                            const ListTile(
                              title: MobileText('No computer is paired.'),
                            ),
                          for (final (:name, :status) in notices.hosts)
                            ListTile(
                              title: Text(name),
                              subtitle: MobileText(switch (status) {
                                .connected => 'Connected',
                                .waiting => 'Not connected',
                                .needsUpdate => 'Update Alera on this computer to be notified.',
                              }),
                            ),
                        ],
                      ),
                    ),
                    if (_unrestricted == false) ...[
                      const SizedBox(height: AleraTokens.spaceSm),
                      Card(
                        child: ListTile(
                          leading: const Icon(Icons.battery_alert_outlined),
                          title: const MobileText('Allow Background Use'),
                          subtitle: const MobileText(
                            'The phone saves battery and may close the connection. Allow Alera to run without that limit.',
                          ),
                          onTap: _askBattery,
                        ),
                      ),
                    ],
                  ],
                  const SizedBox(height: AleraTokens.spaceXl),
                  MobileText(
                    'Notify About',
                    style: theme.textTheme.titleMedium,
                  ),
                  const SizedBox(height: AleraTokens.spaceSm),
                  Card(
                    child: Column(
                      children: [
                        _choice(
                          'Finished Or Failed Work',
                          'An Agent of the group chat ended its work.',
                          value: notices.settings.work,
                          change: (value) =>
                              notices.settings.copyWith(work: value),
                        ),
                        _choice(
                          'Questions',
                          'Someone waits for your answer.',
                          value: notices.settings.questions,
                          change: (value) =>
                              notices.settings.copyWith(questions: value),
                        ),
                        _choice(
                          'Replies',
                          'The lead or a Bot answered in the group chat.',
                          value: notices.settings.replies,
                          change: (value) =>
                              notices.settings.copyWith(replies: value),
                        ),
                      ],
                    ),
                  ),
                  const SizedBox(height: AleraTokens.spaceXl),
                  Card(
                    child: _choice(
                      staysConnected
                          ? 'Show Message Text On Lock Screen'
                          : 'Keep Message Text After Leaving',
                      staysConnected
                          ? 'When off, a locked phone shows only who has news.'
                          : 'When off, notifications show only who has news once you leave Alera or lock the phone.',
                      value: notices.settings.textWhenLocked,
                      change: (value) =>
                          notices.settings.copyWith(textWhenLocked: value),
                    ),
                  ),
                  const SizedBox(height: AleraTokens.spaceMd),
                  MobileText(
                    'Agents you opened yourself are included only after you added them to the group chat.',
                    style: muted,
                  ),
                ],
              ),
      ),
    );
  }
}
