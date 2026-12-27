import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';

import 'dart:async';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_accessory_key.dart';
import 'package:flutter/material.dart';

/// Quick-key strip shown above the keyboard in both input modes.
///
/// Every key is equal: order and visibility come from the saved layout and
/// the saved ordering remains intact. A caller may expose a one-shot key
/// palette beside the strip. Repeatable keys auto-repeat while long-pressed.
/// Presentational: actions flow out via callbacks and configuration lives with
/// the caller.
class const TerminalAccessoryBar({
  super.key,
  required final List<TerminalAccessoryKey> keys,
  required final ValueChanged<List<int>> onKey,
  required final Future<void> Function(TerminalAccessoryAction action) onAction,
  final bool enabled = true,
  final VoidCallback? onMoreKeys,
  final bool showExpandComposer = false,
  final VoidCallback? onExpandComposer,

  /// At the lower right, after everything that types.
  final Widget? trailing,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return ColoredBox(
      color: AleraTokens.surface,
      child: SizedBox(
        height: AleraTokens.accessoryBarHeight,
        child: Row(
          children: [
            Expanded(
              child: _AccessoryKeyStrip(
                keys: keys,
                onKey: onKey,
                onAction: onAction,
                enabled: enabled,
              ),
            ),
            if (showExpandComposer)
              SizedBox.square(
                dimension: AleraTokens.minTapTarget,
                child: IconButton(
                  tooltip: mobileText(context, 'Expand composer'),
                  icon: const Icon(Icons.open_in_full),
                  onPressed: onExpandComposer,
                ),
              ),
            if (onMoreKeys != null)
              SizedBox.square(
                dimension: AleraTokens.minTapTarget,
                child: IconButton(
                  tooltip: mobileText(context, 'More terminal keys'),
                  icon: const Icon(Icons.keyboard_command_key),
                  onPressed: enabled ? onMoreKeys : null,
                ),
              ),
            ?trailing,
            if (onMoreKeys != null || trailing != null)
              const SizedBox(width: AleraTokens.terminalInputInset),
          ],
        ),
      ),
    );
  }
}

/// The scrolling row of keys, with a fade at whichever edge has more keys
/// behind it. Without the fade a key cut off by the viewport reads as a
/// squashed button rather than as a row that continues.
class const _AccessoryKeyStrip({
  required final List<TerminalAccessoryKey> keys,
  required final ValueChanged<List<int>> onKey,
  required final Future<void> Function(TerminalAccessoryAction action) onAction,
  required final bool enabled,
}) extends StatefulWidget {
  @override
  State<_AccessoryKeyStrip> createState() => _AccessoryKeyStripState();
}

class _AccessoryKeyStripState extends State<_AccessoryKeyStrip> {
  final ScrollController _controller = ScrollController();
  bool _fadeStart = false;
  bool _fadeEnd = false;

  @override
  void initState() {
    super.initState();
    _controller.addListener(_syncFades);
    WidgetsBinding.instance.addPostFrameCallback((_) => _syncFades());
  }

  @override
  void didUpdateWidget(_AccessoryKeyStrip oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.keys.length != widget.keys.length) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _syncFades());
    }
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  void _syncFades() {
    if (!mounted || !_controller.hasClients) {
      return;
    }
    final position = _controller.position;
    final start = position.extentBefore > 0;
    final end = position.extentAfter > 0;
    if (start != _fadeStart || end != _fadeEnd) {
      setState(() {
        _fadeStart = start;
        _fadeEnd = end;
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    return Stack(
      children: <Widget>[
        ListView.separated(
          controller: _controller,
          scrollDirection: .horizontal,
          padding: const EdgeInsets.symmetric(
            horizontal: AleraTokens.terminalInputInset,
            vertical: AleraTokens.spaceXs,
          ),
          itemCount: widget.keys.length,
          separatorBuilder: (_, _) =>
              const SizedBox(width: AleraTokens.terminalInputInset),
          itemBuilder: (context, index) => _AccessoryKeyButton(
            key: ValueKey(widget.keys[index].id),
            accessoryKey: widget.keys[index],
            enabled: widget.enabled,
            onKey: widget.onKey,
            onAction: widget.onAction,
          ),
        ),
        if (_fadeStart)
          const _EdgeFade(
            alignment: .centerLeft,
            valueKey: ValueKey<String>('terminal-accessory-fade-start'),
          ),
        if (_fadeEnd)
          const _EdgeFade(
            alignment: .centerRight,
            valueKey: ValueKey<String>('terminal-accessory-fade-end'),
          ),
      ],
    );
  }
}

class const _EdgeFade({
  required final Alignment alignment,
  required final ValueKey<String> valueKey,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final toEdge = alignment == Alignment.centerLeft;
    return Positioned.fill(
      key: valueKey,
      child: IgnorePointer(
        child: Align(
          alignment: alignment,
          child: Container(
            width: AleraTokens.terminalAccessoryFadeWidth,
            decoration: BoxDecoration(
              gradient: LinearGradient(
                begin: toEdge ? Alignment.centerLeft : Alignment.centerRight,
                end: toEdge ? Alignment.centerRight : Alignment.centerLeft,
                colors: <Color>[
                  AleraTokens.surface,
                  AleraTokens.surface.withValues(alpha: 0),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class const _AccessoryKeyButton({
  super.key,
  required final TerminalAccessoryKey accessoryKey,
  required final ValueChanged<List<int>> onKey,
  required final Future<void> Function(TerminalAccessoryAction action) onAction,
  required final bool enabled,
}) extends StatefulWidget {
  @override
  State<_AccessoryKeyButton> createState() => _AccessoryKeyButtonState();
}

class _AccessoryKeyButtonState extends State<_AccessoryKeyButton> {
  Timer? _repeatTimer;
  bool _pressed = false;

  @override
  void dispose() {
    _repeatTimer?.cancel();
    super.dispose();
  }

  void _activate() {
    if (!widget.enabled) return;
    switch (widget.accessoryKey) {
      case TerminalAccessoryBytesKey(:final bytes):
        widget.onKey(bytes);
      case TerminalAccessoryActionKey(:final action):
        unawaited(widget.onAction(action));
    }
  }

  void _startRepeat() {
    if (!widget.enabled) return;
    _repeatTimer?.cancel();
    _setPressed(true);
    _activate();
    _repeatTimer = Timer.periodic(AleraTokens.keyRepeatInterval, (_) {
      _activate();
    });
  }

  @override
  void didUpdateWidget(_AccessoryKeyButton oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!widget.enabled ||
        oldWidget.accessoryKey.id != widget.accessoryKey.id) {
      _stopRepeat();
    }
  }

  void _stopRepeat() {
    _repeatTimer?.cancel();
    _repeatTimer = null;
    _setPressed(false);
  }

  void _setPressed(bool value) {
    if (mounted && _pressed != value) {
      setState(() => _pressed = value);
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final key = widget.accessoryKey;
    final child = AnimatedContainer(
      duration: AleraTokens.durationFast,
      constraints: const BoxConstraints(
        minWidth: AleraTokens.minTapTarget,
        minHeight: AleraTokens.minTapTarget,
      ),
      padding: const EdgeInsets.symmetric(horizontal: AleraTokens.spaceMd),
      alignment: Alignment.center,
      decoration: BoxDecoration(
        color: _pressed
            ? AleraTokens.accentSubtle
            : AleraTokens.surfaceElevated,
        borderRadius: BorderRadius.circular(AleraTokens.radiusSm),
        border: Border.all(color: AleraTokens.borderSubtle),
      ),
      child: switch (key) {
        TerminalAccessoryBytesKey() => Text(
          key.label,
          style: theme.textTheme.labelLarge?.copyWith(
            fontFamily: AleraTokens.monoFontFamily,
          ),
        ),
        TerminalAccessoryActionKey(:final icon) => Icon(
          icon,
          size: AleraTokens.space20,
        ),
      },
    );
    final repeatable = key is TerminalAccessoryBytesKey && key.repeatable;
    return Semantics(
      key: ValueKey<String>('terminal-accessory-${key.id}'),
      button: true,
      enabled: widget.enabled,
      label: key.accessibilityLabel,
      child: Opacity(
        opacity: widget.enabled ? 1 : .45,
        child: repeatable
            ? GestureDetector(
                onTap: widget.enabled ? _activate : null,
                onTapDown: widget.enabled ? (_) => _setPressed(true) : null,
                onTapUp: (_) => _setPressed(false),
                onTapCancel: () => _setPressed(false),
                onLongPressStart: widget.enabled ? (_) => _startRepeat() : null,
                onLongPressEnd: (_) => _stopRepeat(),
                onLongPressCancel: _stopRepeat,
                child: child,
              )
            : Material(
                color: Colors.transparent,
                child: InkWell(
                  borderRadius: .circular(AleraTokens.radiusSm),
                  onTap: widget.enabled ? _activate : null,
                  child: child,
                ),
              ),
      ),
    );
  }
}
