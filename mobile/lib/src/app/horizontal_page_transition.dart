import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:flutter/material.dart';

/// Preview the actual previous route without changing the Navigator's
/// animation controller, so an interrupted drag can safely be restored.
class AleraBackSlide extends ValueNotifier<double> {
  AleraBackSlide._() : super(0);

  static final _slides = Expando<AleraBackSlide>();

  static AleraBackSlide of(PageRoute<dynamic> route) =>
      _slides[route] ??= AleraBackSlide._();

  bool committing = false;
  OverlayEntry? _revealedEntry;

  void reveal(PageRoute<dynamic> route) {
    if (_revealedEntry != null || route.overlayEntries.isEmpty) return;
    final entry = route.overlayEntries.first;
    if (entry.opaque) {
      _revealedEntry = entry;
      entry.opaque = false;
    }
  }

  void reset(PageRoute<dynamic> route) {
    committing = false;
    value = 0;
    final entry = _revealedEntry;
    _revealedEntry = null;
    // An actual route transition owns opacity while its animation is moving.
    if (entry != null &&
        entry.mounted &&
        route.animation?.isCompleted == true) {
      entry.opaque = true;
    }
  }

  void releaseToPop() {
    committing = true;
    _revealedEntry = null;
  }
}

/// Native predictive Back drives the route animation. App-owned edge drags
/// use a separate finger-tracking offset until maybePop succeeds.
class AleraHorizontalPageTransitionsBuilder extends PageTransitionsBuilder {
  const AleraHorizontalPageTransitionsBuilder();

  @override
  Duration get transitionDuration => AleraTokens.durationSlow;

  @override
  Duration get reverseTransitionDuration => AleraTokens.durationMid;

  @override
  Widget buildTransitions<T>(
    PageRoute<T> route,
    BuildContext context,
    Animation<double> animation,
    Animation<double> secondaryAnimation,
    Widget child,
  ) {
    final slide = AleraBackSlide.of(route);
    return AnimatedBuilder(
      animation: Listenable.merge([animation, slide]),
      child: child,
      builder: (context, child) {
        final progress = route.popGestureInProgress
            ? animation.value
            : Curves.easeOutCubic.transform(animation.value);
        final normalOffset = 1 - progress;
        final dragOffset = slide.value;
        final offset = dragOffset == 0
            ? normalOffset
            : slide.committing
            ? dragOffset.sign *
                  (dragOffset.abs() + (1 - dragOffset.abs()) * normalOffset)
            : route.isCurrent
            ? dragOffset
            : normalOffset;
        return FractionalTranslation(
          translation: Offset(offset, 0),
          child: child!,
        );
      },
    );
  }
}
