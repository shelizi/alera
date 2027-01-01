import 'dart:async';

import 'package:flutter/widgets.dart';

/// Calls [onReturn] when the page is seen again, and [onNetwork] when the
/// browser says that the network came back. Returns how to stop.
VoidCallback watchConnectionReturn({
  required Stream<void> network,
  required VoidCallback onReturn,
  required VoidCallback onNetwork,
  VoidCallback? onLeave,
}) {
  final lifecycle = AppLifecycleListener(onShow: onReturn, onHide: onLeave);
  final restored = network.listen((_) => onNetwork());
  return () {
    lifecycle.dispose();
    unawaited(restored.cancel());
  };
}
