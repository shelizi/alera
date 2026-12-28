import 'dart:async';

import 'package:alera_mobile/src/app/app_navigation.dart';
import 'package:alera_mobile/src/app/horizontal_navigation_edges.dart';
import 'package:alera_mobile/src/app/horizontal_page_transition.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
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

class _AleraEdgeBackNavigationState extends State<AleraEdgeBackNavigation>
    with SingleTickerProviderStateMixin {
  static const _commitDistance = 72.0;
  static const _flingDistance = 32.0;
  static const _flingVelocity = 650.0;

  Route<dynamic>? _route;
  double _direction = 0;
  double _distance = 0;
  bool _popInFlight = false;
  PageRoute<dynamic>? _previewRoute;
  AleraBackSlide? _preview;
  late final AnimationController _returnAnimation =
      AnimationController(vsync: this, duration: AleraTokens.durationMid)
        ..addListener(() {
          _preview?.value = _direction * _returnAnimation.value;
        });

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
    final direction = mobileBackEdgeDirection(MediaQuery.of(context), position);
    // The gesture of iOS leaves a guarded page alone, so its guard never gets
    // to go up one folder or close a panel. Only such pages are handled here.
    if (Theme.of(context).platform == TargetPlatform.iOS) {
      return direction > 0 &&
              route is PageRoute<dynamic> &&
              route.popDisposition == RoutePopDisposition.doNotPop
          ? 1
          : 0;
    }
    return direction < 0 && mobileRightEdgeReserved(route)
        ? 0
        : direction.toDouble();
  }

  void _start(DragDownDetails details) {
    _direction = _edgeAt(details.globalPosition);
    _route = _direction == 0 ? null : widget.routeObserver.topRoute;
    _distance = 0;
  }

  void _update(DragUpdateDetails details) {
    final route = _route;
    if (route?.isCurrent != true || _direction == 0) return;
    _distance = (_distance + _direction * details.delta.dx).clamp(
      0.0,
      double.infinity,
    );
    // Sheets retain their own dismissal animation. Guarded pages must first
    // get their normal maybePop confirmation rather than previewing an exit.
    if (route is! PageRoute<dynamic> ||
        MediaQuery.viewInsetsOf(context).bottom > 0 ||
        !route.popGestureEnabled) {
      return;
    }
    if (_preview == null && _distance > 0) {
      _previewRoute = route;
      _preview = AleraBackSlide.of(route)..reveal(route);
    }
    _returnAnimation.value = (_distance / MediaQuery.sizeOf(context).width)
        .clamp(0.0, .98);
  }

  void _clearPreview() {
    _returnAnimation.stop();
    final route = _previewRoute;
    if (route != null) _preview?.reset(route);
    _preview = null;
    _previewRoute = null;
  }

  void _reset() {
    _clearPreview();
    _distance = 0;
    _route = null;
    _direction = 0;
  }

  Future<void> _returnToPage() async {
    if (_preview != null && _previewRoute?.isCurrent == true) {
      try {
        await _returnAnimation
            .animateTo(0, curve: Curves.easeOutCubic)
            .orCancel;
      } on TickerCanceled {
        return;
      }
    }
    _reset();
  }

  Future<void> _end(DragEndDetails details) async {
    final navigator = widget.navigatorKey.currentState;
    final route = _route;
    final velocity = _direction * (details.primaryVelocity ?? 0);
    final commit =
        _distance >= _commitDistance ||
        (_distance >= _flingDistance && velocity >= _flingVelocity);
    if (navigator == null ||
        navigator.userGestureInProgress ||
        route?.isCurrent != true ||
        widget.routeObserver.topRoute != route) {
      _reset();
      return;
    }
    _popInFlight = true;
    try {
      if (!commit) {
        await _returnToPage();
        return;
      }
      // Match Android's back ordering: dismiss the keyboard before leaving.
      if (MediaQuery.viewInsetsOf(context).bottom > 0) {
        await _returnToPage();
        if (mounted) FocusManager.instance.primaryFocus?.unfocus();
        return;
      }
      // A guard may have changed while the finger was down.
      if (route is PageRoute<dynamic> && !route.popGestureEnabled) {
        _clearPreview();
      }
      final preview = _preview;
      if (preview != null) preview.committing = true;
      // Unlike pop(), maybePop respects PopScope and unsaved draft guards.
      await navigator.maybePop();
      if (!mounted) return;
      if (route!.isCurrent ||
          (route is PageRoute<dynamic> &&
              route.animation?.isCompleted == true)) {
        await _returnToPage();
      } else {
        // The route's normal reverse animation continues from the drag offset.
        preview?.releaseToPop();
        _preview = null;
        _previewRoute = null;
        _reset();
      }
    } finally {
      _popInFlight = false;
    }
  }

  @override
  void dispose() {
    _clearPreview();
    _returnAnimation.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final platform = Theme.of(context).platform;
    if (platform != TargetPlatform.android && platform != TargetPlatform.iOS) {
      return widget.child;
    }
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
      ],
    );
  }
}
