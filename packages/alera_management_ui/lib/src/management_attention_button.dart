import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_localizations.dart';

/// Small foreground-only dock monitor. Its read request carries no session
/// transcript or approval payload. Reconnection errors hide stale counts.
class ManagementAttentionButton extends StatefulWidget {
  const ManagementAttentionButton({
    super.key,
    required this.load,
    required void Function(String? target) this.onTap,
    this.active = true,
    this.open = false,
    this.compact = false,
    this.connectionIdentity,
  }) : builder = null;
  const ManagementAttentionButton.builder({
    super.key,
    required this.load,
    required Widget Function(
      BuildContext context,
      ManagementAttention attention,
    )
    this.builder,
    this.active = true,
    this.connectionIdentity,
  }) : onTap = null,
       open = false,
       compact = false;
  final Future<ManagementJson> Function() load;
  final void Function(String? target)? onTap;
  final bool active;
  final bool open;
  final bool compact;
  final Object? connectionIdentity;

  /// Draws something else than the button, such as a page that shows itself
  /// where something waits.
  final Widget Function(BuildContext context, ManagementAttention attention)?
  builder;
  @override
  State<ManagementAttentionButton> createState() =>
      _ManagementAttentionButtonState();
}

class _ManagementAttentionButtonState extends State<ManagementAttentionButton>
    with WidgetsBindingObserver {
  final _attention = ManagementAttention();
  Timer? _timer;
  bool _busy = false;
  bool _foreground = true;
  int _epoch = 0;
  bool get _enabled => widget.active && _foreground;
  @override
  void initState() {
    super.initState();
    final lifecycle = WidgetsBinding.instance.lifecycleState;
    _foreground = lifecycle == null || lifecycle == AppLifecycleState.resumed;
    WidgetsBinding.instance.addObserver(this);
    WidgetsBinding.instance.addPostFrameCallback((_) => unawaited(_refresh()));
  }

  @override
  void didUpdateWidget(covariant ManagementAttentionButton old) {
    super.didUpdateWidget(old);
    if (old.active != widget.active ||
        !identical(old.connectionIdentity, widget.connectionIdentity)) {
      _epoch++;
      _timer?.cancel();
      _attention.invalidate(
        forget: !identical(old.connectionIdentity, widget.connectionIdentity),
      );
      if (_enabled) unawaited(_refresh());
    }
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (!mounted) return;
    setState(() {
      _foreground = state == AppLifecycleState.resumed;
      _epoch++;
      _attention.invalidate();
    });
    _timer?.cancel();
    if (_enabled) unawaited(_refresh());
  }

  Future<void> _refresh() async {
    if (!mounted || !_enabled || _busy) return;
    _timer?.cancel();
    _busy = true;
    final epoch = _epoch;
    try {
      final value = await widget.load();
      if (!mounted || epoch != _epoch || !_enabled) return;
      setState(() => _attention.update(value));
    } catch (_) {
      if (mounted && epoch == _epoch)
        setState(() => _attention.invalidate(forget: true));
    } finally {
      _busy = false;
      if (mounted && _enabled) {
        _timer = Timer(
          Duration(seconds: epoch == _epoch ? 3 : 0),
          () => unawaited(_refresh()),
        );
      }
    }
  }

  @override
  void dispose() {
    _epoch++;
    _timer?.cancel();
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    if (widget.builder case final builder?) return builder(context, _attention);
    final count = _attention.pendingCount + _attention.unreadCount;
    final icon = Badge(
      isLabelVisible: count > 0,
      label: Text(count > 99 ? '99+' : '$count'),
      child: Icon(
        // On a phone this sits beside the Agents tab, which has the robot.
        !widget.compact
            ? Icons.support_agent
            : widget.open
            ? Icons.smart_toy
            : Icons.smart_toy_outlined,
        size: widget.compact ? 16 : 24,
      ),
    );
    void tap() {
      final target = widget.open ? null : _attention.target;
      if (target != null) setState(() => _attention.acknowledge(target));
      widget.onTap!(target);
    }

    return widget.compact
        ? Tooltip(
            message: managementText(
              context,
              'Management Agent · {pending} pending · {unread} new results',
              {
                'pending': _attention.pendingCount,
                'unread': _attention.unreadCount,
              },
            ),
            child: InkWell(
              onTap: tap,
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 8),
                child: icon,
              ),
            ),
          )
        : IconButton(
            tooltip: managementText(
              context,
              'Management Agent · {pending} pending · {unread} new results',
              {
                'pending': _attention.pendingCount,
                'unread': _attention.unreadCount,
              },
            ),
            onPressed: tap,
            icon: icon,
          );
  }
}
