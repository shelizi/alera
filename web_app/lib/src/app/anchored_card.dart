import 'dart:async';
import 'dart:math' as math;

import 'package:alera_mobile/remote_client.dart';
import 'package:flutter/material.dart';

/// Opens and closes an [AnchoredCard] from outside of it.
class AnchoredCardController extends OverlayPortalController {
  int _holds = 0;

  /// Keeps the card open while [menu] runs. A menu opened from the card is a
  /// route of its own, so a click in it counts as a click outside of the card.
  Future<void> holdOpen(Future<void> menu) async {
    _holds++;
    try {
      await menu;
    } finally {
      _holds--;
    }
  }

  @override
  void show() {
    if (!isShowing) super.show();
  }

  @override
  void hide() {
    if (isShowing) super.hide();
  }
}

/// Shows [card] above [child], as the status bar needs it. A click keeps it
/// open until the next click elsewhere.
class const AnchoredCard({
  super.key,
  required final Widget child,
  required final WidgetBuilder card,

  /// Whether resting the mouse on [child] opens the card as well.
  final bool onHover = false,
  final AnchoredCardController? controller,
  final VoidCallback? onOpened,
}) extends StatefulWidget {
  @override
  State<AnchoredCard> createState() => _AnchoredCardState();
}

class _AnchoredCardState extends State<AnchoredCard> {
  late final _portal = widget.controller ?? AnchoredCardController();
  Timer? _timer;
  bool _pinned = false;

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  void _open() {
    if (!_portal.isShowing) widget.onOpened?.call();
    _portal.show();
  }

  void _enter() {
    _timer?.cancel();
    if (widget.onHover) _timer = Timer(AleraTokens.durationSlow, _open);
  }

  void _leave() {
    _timer?.cancel();
    if (!_pinned && widget.onHover) {
      _timer = Timer(AleraTokens.durationMid, _portal.hide);
    }
  }

  void _click() {
    _timer?.cancel();
    if (_pinned && _portal.isShowing) return _close();
    _pinned = true;
    _open();
  }

  void _close() {
    _timer?.cancel();
    _pinned = false;
    _portal.hide();
  }

  @override
  Widget build(BuildContext context) => TapRegion(
    groupId: this,
    onTapOutside: (_) {
      if (_portal._holds == 0) _close();
    },
    child: OverlayPortal.overlayChildLayoutBuilder(
      controller: _portal,
      overlayChildBuilder: (context, anchor) => Positioned.fill(
        child: CustomSingleChildLayout(
          delegate: _Above(
            MatrixUtils.transformRect(
              anchor.childPaintTransform,
              Offset.zero & anchor.childSize,
            ),
          ),
          child: TapRegion(
            groupId: this,
            child: MouseRegion(
              onEnter: (_) => _timer?.cancel(),
              onExit: (_) => _leave(),
              child: Material(
                color: AleraTokens.surfaceElevated,
                elevation: 8,
                clipBehavior: .antiAlias,
                shape: RoundedRectangleBorder(
                  borderRadius: .circular(AleraTokens.radiusLg),
                  side: const BorderSide(color: AleraTokens.border),
                ),
                child: Builder(builder: widget.card),
              ),
            ),
          ),
        ),
      ),
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        onEnter: (_) => _enter(),
        onExit: (_) => _leave(),
        child: GestureDetector(
          behavior: .opaque,
          onTap: _click,
          child: widget.child,
        ),
      ),
    ),
  );
}

class _Above(final Rect anchor) extends SingleChildLayoutDelegate {
  static const _gap = AleraTokens.space6;

  @override
  BoxConstraints getConstraintsForChild(BoxConstraints constraints) =>
      BoxConstraints(
        maxWidth: math.max(0, constraints.maxWidth - _gap * 2),
        maxHeight: math.max(0, anchor.top - _gap * 2),
      );

  @override
  Offset getPositionForChild(Size size, Size child) => Offset(
    anchor.left.clamp(_gap, math.max(_gap, size.width - child.width - _gap)),
    math.max(_gap, anchor.top - child.height - _gap),
  );

  @override
  bool shouldRelayout(_Above old) => old.anchor != anchor;
}
