import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_riverpod/misc.dart';

/// Reads [provider] again unless it is being read, and keeps what it has until
/// then. Call it when something is about to show the provider.
void refreshIdle(WidgetRef ref, ProviderBase<AsyncValue<Object?>> provider) {
  if (!ref.exists(provider) || ref.read(provider).isLoading) return;
  // Without a listener the value is thrown away with the old request.
  final hold = ref.listenManual(provider, (_, _) {});
  ref.invalidate(provider);
  WidgetsBinding.instance.addPostFrameCallback((_) => hold.close());
}
