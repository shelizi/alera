import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/accounts/infra/alera_cloud_api.dart';
import 'package:alera_mobile/src/features/accounts/infra/cloud_server_settings.dart';
import 'package:flutter/material.dart';

/// Changes take effect only on the next application bootstrap. Keeping the
/// live configuration immutable also keeps every in-flight request scoped.
class CloudServerDialog extends StatefulWidget {
  const CloudServerDialog({super.key, required this.active, this.settings});
  final AleraCloudConfiguration active;
  final CloudServerSettings? settings;

  @override
  State<CloudServerDialog> createState() => _CloudServerDialogState();
}

class _CloudServerDialogState extends State<CloudServerDialog> {
  late final CloudServerSettings _settings =
      widget.settings ?? CloudServerSettings();
  late final TextEditingController _controller = TextEditingController(
    text: widget.active.baseUri.toString(),
  );
  String? _error;
  bool _loading = true;
  bool _saving = false;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final saved = await _settings.load();
      if (!mounted) return;
      _controller.text = saved.baseUri.toString();
    } on Object {
      if (mounted) _error = 'Could not read the saved server setting.';
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  Future<void> _save() async {
    setState(() {
      _saving = true;
      _error = null;
    });
    try {
      await _settings.save(_controller.text);
      if (mounted) Navigator.of(context).pop(true);
    } on FormatException catch (error) {
      if (mounted) setState(() => _error = error.message);
    } on Object {
      if (mounted) {
        setState(() => _error = 'Could not save the server setting.');
      }
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final busy = _loading || _saving;
    return AlertDialog(
      title: const MobileText('Cloud Server'),
      content: SingleChildScrollView(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            MobileText('Active: {url}', values: {'url': widget.active.baseUri}),
            const SizedBox(height: 12),
            TextField(
              controller: _controller,
              enabled: !busy,
              autocorrect: false,
              keyboardType: TextInputType.url,
              decoration: InputDecoration(
                labelText: mobileText(context, 'Server URL'),
                hintText: 'https://alera.example.com',
                errorText: _error == null ? null : mobileText(context, _error!),
              ),
            ),
            const SizedBox(height: 8),
            TextButton(
              onPressed: busy
                  ? null
                  : () => setState(() {
                      _controller.text = AleraCloudConfiguration.defaultBaseUrl;
                      _error = null;
                    }),
              child: const MobileText('Disable Cloud'),
            ),
            const SizedBox(height: 8),
            const MobileText(
              'Save and fully restart Alera Mobile to switch servers. Each server has separate accounts and relay keys. Existing local host pairings are unchanged.',
            ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: _saving ? null : () => Navigator.of(context).pop(false),
          child: const MobileText('Cancel'),
        ),
        FilledButton(
          onPressed: busy ? null : _save,
          child: const MobileText('Save'),
        ),
      ],
    );
  }
}
