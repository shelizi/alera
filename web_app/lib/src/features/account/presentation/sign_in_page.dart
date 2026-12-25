import 'package:alera_mobile/remote_client.dart';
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
          .signIn(_login.text.trim(), _password.text);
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
  Widget build(BuildContext context) => Scaffold(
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
                Text(
                  'Sign In to Alera',
                  textAlign: .center,
                  style: Theme.of(context).textTheme.headlineSmall,
                ),
                Text(
                  Uri.base.authority,
                  textAlign: .center,
                  style: AleraTokens.monoStyle,
                ),
                const SizedBox(height: AleraTokens.space8),
                TextField(
                  controller: _login,
                  autofocus: true,
                  autocorrect: false,
                  keyboardType: .emailAddress,
                  textInputAction: .next,
                  autofillHints: const [AutofillHints.username],
                  decoration: const InputDecoration(labelText: 'Email'),
                ),
                TextField(
                  controller: _password,
                  obscureText: true,
                  autofillHints: const [AutofillHints.password],
                  decoration: InputDecoration(
                    labelText: 'Password',
                    errorText: _error,
                  ),
                  onSubmitted: (_) => _submit(),
                ),
                FilledButton(
                  onPressed: _busy ? null : _submit,
                  child: Text(_busy ? 'Signing In' : 'Sign In'),
                ),
              ],
            ),
          ),
        ),
      ),
    ),
  );
}
