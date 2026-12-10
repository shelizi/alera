import 'package:alera_mobile/src/features/terminal/presentation/mobile_terminal_replay_cache.dart';
import 'package:flutter/widgets.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'mobile_terminal_replay_cache_provider.g.dart';

/// One bounded cache per app ProviderContainer, independent of workspace routes.
/// This never watches host connections or keeps a PTY or connection alive.
@Riverpod(keepAlive: true)
MobileTerminalReplayCache mobileTerminalReplayCache(Ref ref) {
  final cache = MobileTerminalReplayCache();
  final observer = _ReplayMemoryObserver(cache);
  WidgetsBinding.instance.addObserver(observer);
  ref.onDispose(() {
    WidgetsBinding.instance.removeObserver(observer);
    cache.dispose();
  });
  return cache;
}

class _ReplayMemoryObserver with WidgetsBindingObserver {
  _ReplayMemoryObserver(this.cache);

  final MobileTerminalReplayCache cache;

  @override
  void didHaveMemoryPressure() => cache.clear();
}
