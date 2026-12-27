import 'dart:async';

import 'package:riverpod_annotation/riverpod_annotation.dart';

extension KeepUnused on Ref {
  /// Keeps what was read for a while after the last widget stopped using it.
  void keepUnused([Duration time = const Duration(minutes: 5)]) {
    final link = keepAlive();
    Timer? unused;
    onCancel(() => unused = Timer(time, link.close));
    onResume(() => unused?.cancel());
    onDispose(() => unused?.cancel());
  }
}
