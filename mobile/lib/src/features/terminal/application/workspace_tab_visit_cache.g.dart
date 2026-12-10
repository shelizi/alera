// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'workspace_tab_visit_cache.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// App-local, bounded metadata only. Never keeps a Host, PTY, controller or
/// subscription alive. A cached list is presentation-only, never an RPC
/// authority or a substitute for a fresh listTabs response.

@ProviderFor(workspaceTabVisitCache)
final workspaceTabVisitCacheProvider = WorkspaceTabVisitCacheProvider._();

/// App-local, bounded metadata only. Never keeps a Host, PTY, controller or
/// subscription alive. A cached list is presentation-only, never an RPC
/// authority or a substitute for a fresh listTabs response.

final class WorkspaceTabVisitCacheProvider
    extends
        $FunctionalProvider<
          WorkspaceTabVisitCache,
          WorkspaceTabVisitCache,
          WorkspaceTabVisitCache
        >
    with $Provider<WorkspaceTabVisitCache> {
  /// App-local, bounded metadata only. Never keeps a Host, PTY, controller or
  /// subscription alive. A cached list is presentation-only, never an RPC
  /// authority or a substitute for a fresh listTabs response.
  WorkspaceTabVisitCacheProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'workspaceTabVisitCacheProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$workspaceTabVisitCacheHash();

  @$internal
  @override
  $ProviderElement<WorkspaceTabVisitCache> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  WorkspaceTabVisitCache create(Ref ref) {
    return workspaceTabVisitCache(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(WorkspaceTabVisitCache value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<WorkspaceTabVisitCache>(value),
    );
  }
}

String _$workspaceTabVisitCacheHash() =>
    r'c20a61ab1dce696487734aea78d68727eeba8d88';
