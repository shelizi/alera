import 'package:flutter/material.dart';

Future<bool> confirmDeviceChange(
  BuildContext context, {
  required String title,
  required String message,
  required String action,
}) async =>
    await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(title),
        content: SelectableText(message),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(context).pop(),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.of(context).pop(true),
            child: Text(action),
          ),
        ],
      ),
    ) ??
    false;

/// The new name, or null when cancelled or left unchanged.
Future<String?> askDeviceName(BuildContext context, String current) async {
  final name = await showDialog<String>(
    context: context,
    builder: (_) => _DeviceNameDialog(current: current),
  );
  return name == null || name.isEmpty || name == current ? null : name;
}

class const _DeviceNameDialog({required final String current})
    extends StatefulWidget {
  @override
  State<_DeviceNameDialog> createState() => _DeviceNameDialogState();
}

class _DeviceNameDialogState extends State<_DeviceNameDialog> {
  // Matches the limit in `cloud/src/relay/devices.rs`.
  static const _maxLength = 64;

  late final _name = TextEditingController(text: widget.current);

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  void _submit() => Navigator.of(context).pop(_name.text.trim());

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const Text('Rename Device'),
    content: TextField(
      controller: _name,
      autofocus: true,
      maxLength: _maxLength,
      decoration: const InputDecoration(labelText: 'Name'),
      onSubmitted: (_) => _submit(),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.of(context).pop(),
        child: const Text('Cancel'),
      ),
      FilledButton(onPressed: _submit, child: const Text('Rename')),
    ],
  );
}
