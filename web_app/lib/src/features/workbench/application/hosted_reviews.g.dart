// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'hosted_reviews.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// Open pull requests of the workspace's repository, as the Host sees them with
/// its own GitHub sign-in.

@ProviderFor(hostedReviews)
final hostedReviewsProvider = HostedReviewsFamily._();

/// Open pull requests of the workspace's repository, as the Host sees them with
/// its own GitHub sign-in.

final class HostedReviewsProvider
    extends
        $FunctionalProvider<
          AsyncValue<MobileHostedReviewList>,
          MobileHostedReviewList,
          FutureOr<MobileHostedReviewList>
        >
    with
        $FutureModifier<MobileHostedReviewList>,
        $FutureProvider<MobileHostedReviewList> {
  /// Open pull requests of the workspace's repository, as the Host sees them with
  /// its own GitHub sign-in.
  HostedReviewsProvider._({
    required HostedReviewsFamily super.from,
    required (String, String) super.argument,
  }) : super(
         retry: neverRetry,
         name: r'hostedReviewsProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$hostedReviewsHash();

  @override
  String toString() {
    return r'hostedReviewsProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  $FutureProviderElement<MobileHostedReviewList> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<MobileHostedReviewList> create(Ref ref) {
    final argument = this.argument as (String, String);
    return hostedReviews(ref, argument.$1, argument.$2);
  }

  @override
  bool operator ==(Object other) {
    return other is HostedReviewsProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$hostedReviewsHash() => r'1d1fcabfa07b9518ac3f3fcf72982794318fb64a';

/// Open pull requests of the workspace's repository, as the Host sees them with
/// its own GitHub sign-in.

final class HostedReviewsFamily extends $Family
    with
        $FunctionalFamilyOverride<
          FutureOr<MobileHostedReviewList>,
          (String, String)
        > {
  HostedReviewsFamily._()
    : super(
        retry: neverRetry,
        name: r'hostedReviewsProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// Open pull requests of the workspace's repository, as the Host sees them with
  /// its own GitHub sign-in.

  HostedReviewsProvider call(String runtimeId, String workspaceId) =>
      HostedReviewsProvider._(argument: (runtimeId, workspaceId), from: this);

  @override
  String toString() => r'hostedReviewsProvider';
}

@ProviderFor(hostedReviewDetail)
final hostedReviewDetailProvider = HostedReviewDetailFamily._();

final class HostedReviewDetailProvider
    extends
        $FunctionalProvider<
          AsyncValue<MobileHostedReviewDetail>,
          MobileHostedReviewDetail,
          FutureOr<MobileHostedReviewDetail>
        >
    with
        $FutureModifier<MobileHostedReviewDetail>,
        $FutureProvider<MobileHostedReviewDetail> {
  HostedReviewDetailProvider._({
    required HostedReviewDetailFamily super.from,
    required (String, String, int) super.argument,
  }) : super(
         retry: neverRetry,
         name: r'hostedReviewDetailProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$hostedReviewDetailHash();

  @override
  String toString() {
    return r'hostedReviewDetailProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  $FutureProviderElement<MobileHostedReviewDetail> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<MobileHostedReviewDetail> create(Ref ref) {
    final argument = this.argument as (String, String, int);
    return hostedReviewDetail(ref, argument.$1, argument.$2, argument.$3);
  }

  @override
  bool operator ==(Object other) {
    return other is HostedReviewDetailProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$hostedReviewDetailHash() =>
    r'a36768a3b973ab15c2211e1d230a93ba68f115e1';

final class HostedReviewDetailFamily extends $Family
    with
        $FunctionalFamilyOverride<
          FutureOr<MobileHostedReviewDetail>,
          (String, String, int)
        > {
  HostedReviewDetailFamily._()
    : super(
        retry: neverRetry,
        name: r'hostedReviewDetailProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  HostedReviewDetailProvider call(
    String runtimeId,
    String workspaceId,
    int number,
  ) => HostedReviewDetailProvider._(
    argument: (runtimeId, workspaceId, number),
    from: this,
  );

  @override
  String toString() => r'hostedReviewDetailProvider';
}

/// The comments of a pull request, or what it changes.

@ProviderFor(hostedReviewContent)
final hostedReviewContentProvider = HostedReviewContentFamily._();

/// The comments of a pull request, or what it changes.

final class HostedReviewContentProvider
    extends
        $FunctionalProvider<
          AsyncValue<MobileHostedReviewContent>,
          MobileHostedReviewContent,
          FutureOr<MobileHostedReviewContent>
        >
    with
        $FutureModifier<MobileHostedReviewContent>,
        $FutureProvider<MobileHostedReviewContent> {
  /// The comments of a pull request, or what it changes.
  HostedReviewContentProvider._({
    required HostedReviewContentFamily super.from,
    required (String, String, int, MobileHostedReviewContentKind)
    super.argument,
  }) : super(
         retry: neverRetry,
         name: r'hostedReviewContentProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$hostedReviewContentHash();

  @override
  String toString() {
    return r'hostedReviewContentProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  $FutureProviderElement<MobileHostedReviewContent> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<MobileHostedReviewContent> create(Ref ref) {
    final argument =
        this.argument as (String, String, int, MobileHostedReviewContentKind);
    return hostedReviewContent(
      ref,
      argument.$1,
      argument.$2,
      argument.$3,
      argument.$4,
    );
  }

  @override
  bool operator ==(Object other) {
    return other is HostedReviewContentProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$hostedReviewContentHash() =>
    r'567f755c987e6ba7cd36a3e3d38b5bc1d858d38e';

/// The comments of a pull request, or what it changes.

final class HostedReviewContentFamily extends $Family
    with
        $FunctionalFamilyOverride<
          FutureOr<MobileHostedReviewContent>,
          (String, String, int, MobileHostedReviewContentKind)
        > {
  HostedReviewContentFamily._()
    : super(
        retry: neverRetry,
        name: r'hostedReviewContentProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// The comments of a pull request, or what it changes.

  HostedReviewContentProvider call(
    String runtimeId,
    String workspaceId,
    int number,
    MobileHostedReviewContentKind kind,
  ) => HostedReviewContentProvider._(
    argument: (runtimeId, workspaceId, number, kind),
    from: this,
  );

  @override
  String toString() => r'hostedReviewContentProvider';
}
