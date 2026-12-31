// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'web_update_ports.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// `main` supplies the browser's.

@ProviderFor(updateAttempts)
final updateAttemptsProvider = UpdateAttemptsProvider._();

/// `main` supplies the browser's.

final class UpdateAttemptsProvider
    extends $FunctionalProvider<UpdateAttempts, UpdateAttempts, UpdateAttempts>
    with $Provider<UpdateAttempts> {
  /// `main` supplies the browser's.
  UpdateAttemptsProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'updateAttemptsProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$updateAttemptsHash();

  @$internal
  @override
  $ProviderElement<UpdateAttempts> $createElement($ProviderPointer pointer) =>
      $ProviderElement(pointer);

  @override
  UpdateAttempts create(Ref ref) {
    return updateAttempts(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(UpdateAttempts value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<UpdateAttempts>(value),
    );
  }
}

String _$updateAttemptsHash() => r'fc288ae02acc16b9540d223aaa9e02c182747063';

/// `main` supplies the browser's.

@ProviderFor(pageReload)
final pageReloadProvider = PageReloadProvider._();

/// `main` supplies the browser's.

final class PageReloadProvider
    extends
        $FunctionalProvider<void Function(), void Function(), void Function()>
    with $Provider<void Function()> {
  /// `main` supplies the browser's.
  PageReloadProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'pageReloadProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$pageReloadHash();

  @$internal
  @override
  $ProviderElement<void Function()> $createElement($ProviderPointer pointer) =>
      $ProviderElement(pointer);

  @override
  void Function() create(Ref ref) {
    return pageReload(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(void Function() value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<void Function()>(value),
    );
  }
}

String _$pageReloadHash() => r'ffce1bb58231b0c4c0821d9bdd543dec53d33a90';

@ProviderFor(pageBuild)
final pageBuildProvider = PageBuildProvider._();

final class PageBuildProvider
    extends $FunctionalProvider<WebBuild, WebBuild, WebBuild>
    with $Provider<WebBuild> {
  PageBuildProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'pageBuildProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$pageBuildHash();

  @$internal
  @override
  $ProviderElement<WebBuild> $createElement($ProviderPointer pointer) =>
      $ProviderElement(pointer);

  @override
  WebBuild create(Ref ref) {
    return pageBuild(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(WebBuild value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<WebBuild>(value),
    );
  }
}

String _$pageBuildHash() => r'6b1010ce2f818e73d78b5bd099f7b7a306a17562';

@ProviderFor(servedBuildReader)
final servedBuildReaderProvider = ServedBuildReaderProvider._();

final class ServedBuildReaderProvider
    extends
        $FunctionalProvider<
          Future<DateTime?> Function(),
          Future<DateTime?> Function(),
          Future<DateTime?> Function()
        >
    with $Provider<Future<DateTime?> Function()> {
  ServedBuildReaderProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'servedBuildReaderProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$servedBuildReaderHash();

  @$internal
  @override
  $ProviderElement<Future<DateTime?> Function()> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  Future<DateTime?> Function() create(Ref ref) {
    return servedBuildReader(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(Future<DateTime?> Function() value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<Future<DateTime?> Function()>(value),
    );
  }
}

String _$servedBuildReaderHash() => r'ac72ce38c748dda60ebc04cc328afd920c5e01b0';
