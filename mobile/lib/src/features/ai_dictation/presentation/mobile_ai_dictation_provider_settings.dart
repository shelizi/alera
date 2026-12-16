import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';

import 'dart:async';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_dropdown_field.dart';
import 'package:alera_mobile/src/design_system/forms/alera_text_field.dart';
import 'package:alera_mobile/src/features/ai_dictation/application/mobile_ai_dictation_provider_credentials.dart';
import 'package:alera_mobile/src/features/ai_dictation/domain/mobile_ai_dictation_settings.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

final _credentialLog = Logger('MobileAiDictationProviderSettings');

class const MobileAiDictationProviderSettings({
  super.key,
  required final MobileAiDictationSettings settings,
  required final ValueChanged<MobileAiDictationSettings> onChanged,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final openAi = settings.engine == MobileAiDictationEngine.openAiCompatible;
    final codex = settings.engine == MobileAiDictationEngine.codexSubscription;
    if (!openAi && !codex) return const SizedBox.shrink();
    return Column(
      crossAxisAlignment: .stretch,
      children: <Widget>[
        const SizedBox(height: AleraTokens.spaceXl),
        MobileText(
          'Remote Provider',
          style: Theme.of(context).textTheme.titleMedium,
        ),
        const SizedBox(height: AleraTokens.space4),
        MobileText(
          settings.location == MobileAiDictationLocation.thisDevice
              ? 'Configure the API called directly by this mobile app.'
              : 'Configure the provider called by the paired runtime.',
          style: Theme.of(context).textTheme.bodySmall
              ?.copyWith(color: AleraTokens.foregroundMuted),
        ),
        const SizedBox(height: AleraTokens.spaceSm),
        Card(
          child: Padding(
            padding: AleraTokens.contentPadding,
            child: Column(
              crossAxisAlignment: .stretch,
              children: <Widget>[
                if (openAi) ...<Widget>[
                  _CommittedProviderField(
                    label: 'Base URL',
                    value: settings.providerBaseUrl,
                    hintText: 'https://api.openai.com/v1',
                    onChanged: (value) =>
                        onChanged(settings.copyWith(providerBaseUrl: value)),
                  ),
                  const SizedBox(height: AleraTokens.spaceMd),
                  _CommittedProviderField(
                    label: 'Model',
                    value: settings.providerModel,
                    hintText: 'gpt-4o-mini-transcribe',
                    onChanged: (value) =>
                        onChanged(settings.copyWith(providerModel: value)),
                  ),
                  const SizedBox(height: AleraTokens.spaceMd),
                  if (settings.location == MobileAiDictationLocation.thisDevice)
                    _DirectTokenField(baseUrl: settings.providerBaseUrl)
                  else
                    const MobileText(
                      'The runtime uses the API token configured in desktop AI Dictation settings.',
                    ),
                ],
                if (codex)
                  _CommittedProviderField(
                    label: 'Realtime Model',
                    value: settings.codexRealtimeModel ?? '',
                    hintText: 'Subscription default',
                    allowEmpty: true,
                    onChanged: (value) => onChanged(
                      settings.copyWith(
                        codexRealtimeModel: value,
                        clearCodexRealtimeModel: value.isEmpty,
                      ),
                    ),
                  ),
                const SizedBox(height: AleraTokens.spaceMd),
                AleraDropdownField<int>(
                  value: settings.providerTimeoutSeconds,
                  labelText: mobileText(context, 'Request Timeout'),
                  entries: <AleraDropdownFieldEntry<int>>[
                    AleraDropdownFieldEntry<int>(
                      value: 30,
                      label: mobileText(context, '30 Seconds'),
                    ),
                    AleraDropdownFieldEntry<int>(
                      value: 60,
                      label: mobileText(context, '60 Seconds'),
                    ),
                    AleraDropdownFieldEntry<int>(
                      value: 120,
                      label: mobileText(context, '120 Seconds'),
                    ),
                    AleraDropdownFieldEntry<int>(
                      value: 300,
                      label: mobileText(context, '300 Seconds'),
                    ),
                  ],
                  onChanged: (value) => onChanged(
                    settings.copyWith(providerTimeoutSeconds: value),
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

class const _DirectTokenField({required final String baseUrl})
    extends ConsumerStatefulWidget {
  @override
  ConsumerState<_DirectTokenField> createState() => _DirectTokenFieldState();
}

class _DirectTokenFieldState extends ConsumerState<_DirectTokenField> {
  final TextEditingController _controller = TextEditingController();

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    try {
      await ref
          .read(mobileAiDictationCredentialStoreProvider)
          .saveToken(_controller.text, baseUrl: widget.baseUrl);
      _controller.clear();
      ref.invalidate(mobileAiDictationCredentialStatusProvider(widget.baseUrl));
    } on Object catch (error) {
      _credentialLog.warning('mobile dictation token save failed', error);
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text(error.toString())));
      }
    }
  }

  Future<void> _clear() async {
    try {
      await ref.read(mobileAiDictationCredentialStoreProvider).clearToken();
      ref.invalidate(mobileAiDictationCredentialStatusProvider(widget.baseUrl));
    } on Object catch (error) {
      _credentialLog.warning('mobile dictation token removal failed', error);
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text(error.toString())));
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final status = ref.watch(
      mobileAiDictationCredentialStatusProvider(widget.baseUrl),
    );
    final configured = status.value?.configured == true;
    final matches = status.value?.matchesBaseUrl == true;
    return Column(
      crossAxisAlignment: .stretch,
      children: <Widget>[
        AleraTextField(
          key: const ValueKey<String>('mobile-ai-dictation-api-token'),
          controller: _controller,
          labelText: mobileText(context, 'API Token'),
          hintText: configured
              ? mobileText(context, 'Replace saved token')
              : 'Bearer token',
          obscureText: true,
          enableSuggestions: false,
          autocorrect: false,
          onSubmitted: (_) => unawaited(_save()),
        ),
        const SizedBox(height: AleraTokens.spaceSm),
        Text(
          status.hasError
              ? mobileText(context, 'Token status could not be read: {error}', {
                  'error': status.error,
                })
              : configured && !matches
              ? mobileText(
                  context,
                  'The saved token belongs to another API origin.',
                )
              : configured
              ? mobileText(
                  context,
                  'A token is stored securely on this mobile device.',
                )
              : mobileText(
                  context,
                  'No token is stored. Tokenless APIs are supported.',
                ),
          style: Theme.of(context).textTheme.bodySmall?.copyWith(
            color: status.hasError || (configured && !matches)
                ? AleraTokens.error
                : AleraTokens.foregroundMuted,
          ),
        ),
        const SizedBox(height: AleraTokens.spaceSm),
        Wrap(
          alignment: .end,
          spacing: AleraTokens.spaceSm,
          children: <Widget>[
            if (configured)
              OutlinedButton(
                onPressed: () => unawaited(_clear()),
                child: const MobileText('Remove Token'),
              ),
            FilledButton(
              onPressed: () => unawaited(_save()),
              child: MobileText(configured ? 'Replace Token' : 'Save Token'),
            ),
          ],
        ),
      ],
    );
  }
}

class const _CommittedProviderField({
  required final String label,
  required final String value,
  required final String hintText,
  required final ValueChanged<String> onChanged,
  final bool allowEmpty = false,
}) extends StatefulWidget {
  @override
  State<_CommittedProviderField> createState() =>
      _CommittedProviderFieldState();
}

class _CommittedProviderFieldState extends State<_CommittedProviderField> {
  late final TextEditingController _controller;
  late final FocusNode _focus;

  @override
  void initState() {
    super.initState();
    _controller = TextEditingController(text: widget.value);
    _focus = FocusNode()..addListener(_handleFocus);
  }

  @override
  void dispose() {
    _focus
      ..removeListener(_handleFocus)
      ..dispose();
    _controller.dispose();
    super.dispose();
  }

  void _handleFocus() {
    if (!_focus.hasFocus) _save();
  }

  void _save() {
    final value = _controller.text.trim();
    if ((value.isNotEmpty || widget.allowEmpty) && value != widget.value) {
      widget.onChanged(value);
    }
  }

  @override
  Widget build(BuildContext context) => AleraTextField(
    controller: _controller,
    focusNode: _focus,
    labelText: mobileText(context, widget.label),
    hintText: widget.hintText == 'Subscription default'
        ? mobileText(context, 'Subscription default')
        : widget.hintText,
    onSubmitted: (_) => _save(),
  );
}
