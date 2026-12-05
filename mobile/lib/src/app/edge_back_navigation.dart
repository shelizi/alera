import 'dart:async';

import 'package:alera_mobile/src/app/app_navigation.dart';
import 'package:alera_mobile/src/app/horizontal_navigation_edges.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

/// Android may intercept Back before Flutter receives a pointer. For touches
/// actually delivered to the app, reserve an edge-only fallback even when
/// the device reports native gesture insets. Cancelled native gestures and
/// already active Navigator gestures never commit an application pop.
class AleraEdgeBackNavigation extends StatefulWidget {
  const AleraEdgeBackNavigation({
    super.key,
    required this.navigatorKey,
    required this.routeObserver,
    required this.child,
  });

  final GlobalKey<NavigatorState> navigatorKey;
  final AleraRouteObserver routeObserver;
  final Widget child;

  @override
  State<AleraEdgeBackNavigation> createState() =>
      _AleraEdgeBackNavigationState();
}

class _AleraEdgeBackNavigationState extends State<AleraEdgeBackNavigation> {
  static const _commitDistance = 72.0;
  static const _flingDistance = 32.0;
  static const _flingVelocity = 650.0;

  Route<dynamic>? _route;
  double _direction = 0;
  double _distance = 0;
  bool _popInFlight = false;

  bool _canSwipe(Route<dynamic>? route) =>
      route is PageRoute<dynamic> ||
      (route is ModalBottomSheetRoute<dynamic> &&
          route.isDismissible &&
          route.enableDrag);

  double _edgeAt(Offset position) {
    final navigator = widget.navigatorKey.currentState;
    final route = widget.routeObserver.topRoute;
    if (navigator == null ||
        !navigator.canPop() ||
        navigator.userGestureInProgress ||
        _popInFlight ||
        !_canSwipe(route) ||
        route?.isCurrent != true) {
      return 0;
    }
    return mobileBackEdgeDirection(MediaQuery.of(context), position).toDouble();
  }

  void _start(DragDownDetails details) {
    _direction = _edgeAt(details.globalPosition);
    _route = _direction == 0 ? null : widget.routeObserver.topRoute;
    _distance = 0;
  }

  void _update(DragUpdateDetails details) {
    if (_route?.isCurrent != true || _direction == 0) return;
    setState(() {
      _distance = (_distance + _direction * details.delta.dx).clamp(
        0.0,
        double.infinity,
      );
    });
  }

  void _reset() {
    if (_distance != 0) {
      setState(() => _distance = 0);
    }
    _route = null;
    _direction = 0;
  }

  Future<void> _end(DragEndDetails details) async {
    final navigator = widget.navigatorKey.currentState;
    final route = _route;
    final velocity = _direction * (details.primaryVelocity ?? 0);
    final commit =
        _distance >= _commitDistance ||
        (_distance >= _flingDistance && velocity >= _flingVelocity);
    _reset();
    if (!commit ||
        navigator == null ||
        navigator.userGestureInProgress ||
        route?.isCurrent != true ||
        widget.routeObserver.topRoute != route) {
      return;
    }
    // Match Android's back ordering: dismiss the keyboard before leaving.
    if (MediaQuery.viewInsetsOf(context).bottom > 0) {
      FocusManager.instance.primaryFocus?.unfocus();
      return;
    }
    // Unlike pop(), maybePop respects PopScope and unsaved draft guards.
    _popInFlight = true;
    try {
      await navigator.maybePop();
    } finally {
      _popInFlight = false;
    }
  }

  @override
  Widget build(BuildContext context) {
    // iOS already has an interactive edge gesture on MaterialPageRoute.
    if (Theme.of(context).platform != TargetPlatform.android) {
      return widget.child;
    }
    final progress = (_distance / _commitDistance).clamp(0.0, 1.0);
    final colors = Theme.of(context).colorScheme;
    // Hit-test the transparent overlay before the page. It contributes its
    // edge recognizer to the arena first, but does not block the underlying
    // widgets. Vertical scrolling, taps and non-edge drags remain normal.
    return Stack(
      fit: StackFit.expand,
      children: [
        widget.child,
        Positioned.fill(
          child: RawGestureDetector(
            behavior: HitTestBehavior.translucent,
            excludeFromSemantics: true,
            gestures: {
              MobileNavigationDragRecognizer:
                  GestureRecognizerFactoryWithHandlers<
                    MobileNavigationDragRecognizer
                  >(() => MobileNavigationDragRecognizer(debugOwner: this), (
                    recognizer,
                  ) {
                    recognizer.allowed = (position) => _edgeAt(position) != 0;
                    recognizer.onPointerCancelled = _reset;
                    recognizer
                      ..dragStartBehavior = DragStartBehavior.down
                      ..onDown = _start
                      ..onUpdate = _update
                      ..onEnd = (details) {
                        unawaited(_end(details));
                      }
                      ..onCancel = _reset;
                  }),
            },
            child: const SizedBox.expand(),
          ),
        ),
        if (_distance > 0 && _direction != 0)
          Align(
            alignment: _direction > 0
                ? Alignment.centerLeft
                : Alignment.centerRight,
            child: IgnorePointer(
              child: ExcludeSemantics(
                child: Opacity(
                  opacity: (progress * 2).clamp(0.0, 1.0),
                  child: Container(
                    margin: const EdgeInsets.symmetric(horizontal: 6),
                    width: 38,
                    height: 38,
                    decoration: BoxDecoration(
                      shape: BoxShape.circle,
                      color: progress >= 1
                          ? colors.primary
                          : colors.surfaceContainerHigh,
                    ),
                    child: Icon(
                      _direction > 0 ? Icons.chevron_left : Icons.chevron_right,
                      color: progress >= 1
                          ? colors.onPrimary
                          : colors.onSurface,
                    ),
                  ),
                ),
              ),
            ),
          ),
      ],
    );
  }
}
