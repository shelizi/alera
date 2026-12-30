import 'dart:async';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_current_scope_guard.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

class DesktopFileNavigationScreen extends ConsumerStatefulWidget {
  const DesktopFileNavigationScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.entry,
    required this.client,
    required this.includeHidden,
    required this.isCurrent,
  });
  final String hostId;
  final String workspaceId;
  final MobileWorkspaceDirectoryEntry entry;
  final MobileRuntimeClient client;
  final bool includeHidden;
  final bool Function() isCurrent;

  @override
  ConsumerState<DesktopFileNavigationScreen> createState() =>
      _DesktopFileNavigationScreenState();
}

class _DesktopFileNavigationScreenState
    extends ConsumerState<DesktopFileNavigationScreen>
    with MobileCurrentScopeGuard<DesktopFileNavigationScreen> {
  List<String> _windows = const [];
  String? _window;
  DesktopNavigationAction _action = DesktopNavigationAction.open;
  bool _loading = false;
  bool _submitted = false;
  bool _pending = false;
  String? _notice;
  int _epoch = 0;
  bool get _current => mounted && !currentScopeRetired && widget.isCurrent();

  @override
  void initState() {
    super.initState();
    watchCurrentScope(
      isCurrent: () => widget.isCurrent(),
      onScopeLost: _retireScope,
    );
    unawaited(_loadWindows());
  }

  void _checkScope() => checkCurrentScope();

  void _retireScope() {
    setState(() {
      _epoch++;
      _loading = false;
      _pending = false;
      _window = null;
      _windows = const [];
      _notice = _submitted
          ? 'Navigation is unconfirmed. Check the original desktop window.'
          : 'Host or file changed. Reopen desktop navigation.';
    });
  }

  @override
  void dispose() {
    _epoch++;
    super.dispose();
  }

  Future<void> _loadWindows() async {
    if (!_current || _loading || _submitted) return;
    final epoch = ++_epoch;
    setState(() {
      _loading = true;
      _windows = const [];
      _window = null;
      _notice = null;
    });
    try {
      final windows = parseDesktopNavigationWindows(
        await widget.client.listDesktopNavigationWindows(),
      );
      if (!_current || epoch != _epoch) return;
      setState(() {
        _windows = windows;
        _window = windows.length == 1 ? windows.single : null;
        if (windows.isEmpty) {
          _notice = 'No connected Alera desktop window. Open Classic or GPUI on the Host, then refresh.';
        }
      });
    } on Object {
      if (_current && epoch == _epoch) {
        setState(
          () => _notice =
              'Unable to find connected desktop windows. Refresh to try again.',
        );
      }
    } finally {
      if (mounted && epoch == _epoch) setState(() => _loading = false);
    }
  }

  bool _matches(
    DesktopNavigationReceipt receipt,
    String window,
    DesktopNavigationAction action, {
    String? id,
  }) =>
      receipt.target.workspaceId == widget.workspaceId &&
      receipt.target.relativePath == widget.entry.relativePath &&
      receipt.target.windowId == window &&
      receipt.target.action == action &&
      validDesktopNavigationRequestId(receipt.requestId) &&
      (id == null || receipt.requestId == id);

  Future<void> _navigate() async {
    final window = _window;
    final action = _action;
    if (!_current ||
        _loading ||
        _submitted ||
        window == null ||
        !_windows.contains(window)) {
      return;
    }
    final epoch = ++_epoch;
    setState(() {
      _submitted = true;
      _pending = true;
      _notice = 'Sending navigation to desktop…';
    });
    try {
      var receipt = await widget.client.requestDesktopNavigation(
        workspaceId: widget.workspaceId,
        entry: widget.entry,
        windowId: window,
        action: action,
        includeHidden: widget.includeHidden,
      );
      if (!_current || epoch != _epoch) return;
      if (!_matches(receipt, window, action) || !receipt.pending) {
        throw const FormatException('Desktop receipt differs');
      }
      final id = receipt.requestId;
      setState(() => _notice = 'Waiting for the desktop window to confirm…');
      final clock = Stopwatch()..start();
      while (receipt.pending && clock.elapsed < const Duration(seconds: 16)) {
        await Future<void>.delayed(const Duration(milliseconds: 500));
        if (!_current || epoch != _epoch) return;
        receipt = await widget.client.pollDesktopNavigation(receipt);
        if (!_current || epoch != _epoch) return;
        if (!_matches(receipt, window, action, id: id)) {
          throw const FormatException('Desktop receipt differs');
        }
      }
      if (!_current || epoch != _epoch) return;
      setState(
        () => _notice = receipt.applied
            ? (action == DesktopNavigationAction.open
                  ? 'Desktop confirmed the file is open.'
                  : 'Desktop confirmed the file is revealed in Explorer.')
            : receipt.pending
            ? 'Navigation is unconfirmed. Check the desktop before trying again.'
            : _failure(receipt.errorCode),
      );
    } on Object {
      if (_current && epoch == _epoch) {
        setState(
          () => _notice = 'Navigation is unconfirmed. Check the desktop before trying again.',
        );
      }
    } finally {
      if (mounted && epoch == _epoch) setState(() => _pending = false);
    }
  }

  String _failure(String? code) => switch (code) {
    'ui_disconnected' =>
      'Desktop disconnected before confirmation. Check the desktop.',
    'ui_timeout' => 'Desktop did not confirm in time. Check the desktop.',
    'file_missing' || 'invalid_path' || 'workspace_missing' =>
      'Desktop could not find the selected file or workspace.',
    'ui_not_ready' ||
    'not_visible' => 'Desktop could not confirm the file is visible.',
    _ => 'Desktop did not confirm navigation. Check the selected window.',
  };

  @override
  Widget build(BuildContext context) {
    ref.listen(
      hostConnectionControllerProvider(widget.hostId),
      (_, _) => _checkScope(),
    );
    final editable = _current && !_loading && !_submitted;
    return Scaffold(
      appBar: AppBar(
        title: const MobileText('Desktop navigation'),
        actions: [
          IconButton(
            tooltip: mobileText(context, 'Refresh desktop windows'),
            onPressed: editable ? _loadWindows : null,
            icon: const Icon(Icons.refresh),
          ),
        ],
      ),
      body: SafeArea(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Expanded(
              child: ListView(
                padding: const EdgeInsets.all(16),
                children: [
                  const Icon(Icons.desktop_windows_outlined, size: 48),
                  const SizedBox(height: 12),
                  Text(
                    widget.entry.name,
                    style: Theme.of(context).textTheme.titleLarge,
                  ),
                  SelectableText('/${widget.entry.relativePath}'),
                  const SizedBox(height: 16),
                  const MobileText('Choose desktop window'),
                  if (_windows.isNotEmpty)
                    RadioGroup<String>(
                      groupValue: _window,
                      onChanged: (value) {
                        if (editable) setState(() => _window = value);
                      },
                      child: Column(
                        children: [
                          for (final window in _windows)
                            RadioListTile<String>(
                              key: ValueKey('desktop-window-$window'),
                              value: window,
                              enabled: editable,
                              title: Text(desktopNavigationWindowLabel(window)),
                            ),
                        ],
                      ),
                    ),
                  if (_windows.isNotEmpty) ...[
                    const Divider(),
                    const MobileText('Action'),
                    RadioGroup<DesktopNavigationAction>(
                      groupValue: _action,
                      onChanged: (value) {
                        if (editable && value != null) {
                          setState(() => _action = value);
                        }
                      },
                      child: Column(
                        children: [
                          for (final action in DesktopNavigationAction.values)
                            RadioListTile<DesktopNavigationAction>(
                              value: action,
                              enabled: editable,
                              title: MobileText(action.label),
                              subtitle: MobileText(
                                action == DesktopNavigationAction.open
                                    ? 'Open or reuse Alera’s built-in editor tab'
                                    : 'Highlight the file in Alera’s Explorer',
                              ),
                            ),
                        ],
                      ),
                    ),
                    const SizedBox(height: 8),
                    const MobileText(
                      'This changes the selected desktop window, not the phone. No external application or command is launched.',
                    ),
                  ],
                  if (_loading) const LinearProgressIndicator(),
                  if (_notice != null && !_submitted && !currentScopeRetired)
                    Padding(
                      padding: const EdgeInsets.symmetric(vertical: 12),
                      child: MobileText(_notice!),
                    ),
                ],
              ),
            ),
            Padding(
              padding: const EdgeInsets.all(12),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  if (_pending && !currentScopeRetired)
                    const LinearProgressIndicator(),
                  if ((_submitted || currentScopeRetired) && _notice != null)
                    Padding(
                      padding: const EdgeInsets.symmetric(vertical: 8),
                      child: MobileText(_notice!),
                    ),
                  if (_pending && !currentScopeRetired)
                    const MobileText(
                      'A delivered request may still complete after you leave.',
                    ),
                  _submitted || currentScopeRetired
                      ? FilledButton(
                          onPressed: () => Navigator.of(context).pop(),
                          child: const MobileText('Done'),
                        )
                      : FilledButton.icon(
                          key: const ValueKey('desktop-navigation-confirm'),
                          onPressed: editable && _window != null
                              ? _navigate
                              : null,
                          icon: const Icon(Icons.desktop_windows_outlined),
                          label: const MobileText('Send to desktop'),
                        ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
