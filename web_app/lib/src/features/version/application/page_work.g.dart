// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'page_work.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning

@ProviderFor(pageWork)
final pageWorkProvider = PageWorkProvider._();

final class PageWorkProvider
    extends $FunctionalProvider<PageWork, PageWork, PageWork>
    with $Provider<PageWork> {
  PageWorkProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'pageWorkProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$pageWorkHash();

  @$internal
  @override
  $ProviderElement<PageWork> $createElement($ProviderPointer pointer) =>
      $ProviderElement(pointer);

  @override
  PageWork create(Ref ref) {
    return pageWork(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(PageWork value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<PageWork>(value),
    );
  }
}

String _$pageWorkHash() => r'c44f3ffcc2acdd2dfadbcc98f68bf05f82ffbde0';
