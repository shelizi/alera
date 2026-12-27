import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

class const SignInPage({super.key}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<SignInPage> createState() => _SignInPageState();
}

class _SignInPageState extends ConsumerState<SignInPage> {
  static const _formWidth = 360.0;

  final _login = TextEditingController();
  final _password = TextEditingController();
  bool _remember = false;
  bool _busy = false;
  String? _error;

  @override
  void dispose() {
    _login.dispose();
    _password.dispose();
    super.dispose();
  }

  Future<void> _submit() async {
    if (_busy) return;
    if (_login.text.trim().isEmpty || _password.text.isEmpty) {
      setState(() => _error = 'Enter your email and password.');
      return;
    }
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await ref
          .read(webAccountControllerProvider.notifier)
          .signIn(_login.text.trim(), _password.text, remember: _remember);
      TextInput.finishAutofillContext();
    } on Object catch (error) {
      if (!mounted) return;
      setState(() {
        _busy = false;
        _error = error is AleraCloudException
            ? error.message
            : 'Could not reach the server.';
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final muted = Theme.of(context).textTheme.bodySmall
        ?.copyWith(color: AleraTokens.foregroundMuted);
    return Scaffold(
      body: Center(
        child: SingleChildScrollView(
          padding: AleraTokens.pagePadding,
          child: SizedBox(
            width: _formWidth,
            child: AutofillGroup(
              child: Column(
                mainAxisSize: .min,
                crossAxisAlignment: .stretch,
                spacing: AleraTokens.space12,
                children: [
                  Tr(
                    'Sign In to Alera',
                    textAlign: .center,
                    style: Theme.of(context).textTheme.headlineSmall,
                  ),
                  Text(
                    Uri.base.authority,
                    textAlign: .center,
                    style: AleraTokens.monoStyle,
                  ),
                  if (ref.watch(webSessionStoreProvider).openElsewhere)
                    Text(
                      context.tr(
                        'Alera is already open in another tab or window of this browser. A Host opened here as well disconnects there.',
                      ),
                      textAlign: .center,
                      style: muted,
                    ),
                  const SizedBox(height: AleraTokens.space8),
                  TextField(
                    controller: _login,
                    autofocus: true,
                    autocorrect: false,
                    keyboardType: .emailAddress,
                    textInputAction: .next,
                    autofillHints: const [AutofillHints.username],
                    decoration: InputDecoration(labelText: context.tr('Email')),
                  ),
                  TextField(
                    controller: _password,
                    obscureText: true,
                    autofillHints: const [AutofillHints.password],
                    decoration: InputDecoration(
                      labelText: context.tr('Password'),
                      errorText: _error,
                    ),
                    onSubmitted: (_) => _submit(),
                  ),
                  CheckboxListTile(
                    value: _remember,
                    onChanged: _busy
                        ? null
                        : (value) => setState(() => _remember = value ?? false),
                    contentPadding: EdgeInsets.zero,
                    controlAffinity: .leading,
                    title: const Tr('Remember This Device'),
                    subtitle: Text(
                      context.tr(
                        'Stay signed in after closing this window, for up to 30 days without a visit. Use it only on your own device.',
                      ),
                      style: muted,
                    ),
                  ),
                  FilledButton(
                    onPressed: _busy ? null : _submit,
                    child: Text(
                      _busy ? context.tr('Signing In') : context.tr('Sign In'),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
