// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'web_update.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// When the newer build on the server was made, or null while the page knows of
/// none. It looks on opening, on coming back and now and then while visible,
/// and reloads by itself only a hidden page that has nothing going on.

@ProviderFor(WebUpdate)
final webUpdateProvider = WebUpdateProvider._();

/// When the newer build on the server was made, or null while the page knows of
/// none. It looks on opening, on coming back and now and then while visible,
/// and reloads by itself only a hidden page that has nothing going on.
final class WebUpdateProvider extends $NotifierProvider<WebUpdate, DateTime?> {
  /// When the newer build on the server was made, or null while the page knows of
  /// none. It looks on opening, on coming back and now and then while visible,
  /// and reloads by itself only a hidden page that has nothing going on.
  WebUpdateProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'webUpdateProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$webUpdateHash();

  @$internal
  @override
  WebUpdate create() => WebUpdate();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(DateTime? value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<DateTime?>(value),
    );
  }
}

String _$webUpdateHash() => r'f382430bf5cad562d150a160bea3d18bb0a90e40';

/// When the newer build on the server was made, or null while the page knows of
/// none. It looks on opening, on coming back and now and then while visible,
/// and reloads by itself only a hidden page that has nothing going on.

abstract class _$WebUpdate extends $Notifier<DateTime?> {
  DateTime? build();
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref = this.ref as $Ref<DateTime?, DateTime?>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<DateTime?, DateTime?>,
              DateTime?,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, build);
  }
}
