import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:flutter/material.dart';

/// Animate committed navigation without retaining two live terminal views.
///
/// Keeping outgoing and incoming terminal widgets alive simultaneously would
/// claim two Host viewports and can race session detach/attach. This widget
/// only translates the selected child, leaving its normal identity
/// and session lifetime intact. Retained Host sections can use it as well.
class DirectionalTabTransition extends StatefulWidget {
  const DirectionalTabTransition({
    super.key,
    required this.pageIdentity,
    required this.index,
    required this.child,
  });

  final Object? pageIdentity;
  final int index;
  final Widget child;

  @override
  State<DirectionalTabTransition> createState() =>
      _DirectionalTabTransitionState();
}

class _DirectionalTabTransitionState extends State<DirectionalTabTransition>
    with SingleTickerProviderStateMixin {
  late final _motion = AnimationController(
    vsync: this,
    duration: AleraTokens.durationMid,
    value: 1,
  );
  int _direction = 1;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (MediaQuery.disableAnimationsOf(context)) {
      _motion.value = 1;
    }
  }

  @override
  void didUpdateWidget(DirectionalTabTransition oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.pageIdentity == oldWidget.pageIdentity) return;
    final step = widget.index.compareTo(oldWidget.index);
    if (widget.pageIdentity == null ||
        oldWidget.pageIdentity == null ||
        widget.index < 0 ||
        oldWidget.index < 0 ||
        step == 0 ||
        MediaQuery.disableAnimationsOf(context)) {
      _motion.value = 1;
      return;
    }
    _direction = step;
    _motion.forward(from: 0);
  }

  @override
  void dispose() {
    _motion.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ClipRect(
    child: AnimatedBuilder(
      animation: _motion,
      child: widget.child,
      builder: (context, child) {
        final progress = Curves.easeOutCubic.transform(_motion.value);
        // Use a partial-width slide: the next page appears immediately while
        // it moves into place, even if the Host is still attaching its PTY.
        return FractionalTranslation(
          key: const ValueKey('directional-tab-slide'),
          translation: Offset(_direction * (1 - progress) * .32, 0),
          child: child,
        );
      },
    ),
  );
}
