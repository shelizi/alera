// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'code_review_provider.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning

@ProviderFor(codeReviewService)
final codeReviewServiceProvider = CodeReviewServiceProvider._();

final class CodeReviewServiceProvider
    extends
        $FunctionalProvider<
          CodeReviewService,
          CodeReviewService,
          CodeReviewService
        >
    with $Provider<CodeReviewService> {
  CodeReviewServiceProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'codeReviewServiceProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$codeReviewServiceHash();

  @$internal
  @override
  $ProviderElement<CodeReviewService> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  CodeReviewService create(Ref ref) {
    return codeReviewService(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(CodeReviewService value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<CodeReviewService>(value),
    );
  }
}

String _$codeReviewServiceHash() => r'd1ec043f89a447cc779b32588df953ca5d3ff1e8';
