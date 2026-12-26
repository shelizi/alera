// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'mobile_agent_feed.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// Null with a Host that does not keep finished turns for phones.

@ProviderFor(mobileAgentFeedRows)
final mobileAgentFeedRowsProvider = MobileAgentFeedRowsFamily._();

/// Null with a Host that does not keep finished turns for phones.

final class MobileAgentFeedRowsProvider
    extends
        $FunctionalProvider<
          List<MobileAgentFeedRow>?,
          List<MobileAgentFeedRow>?,
          List<MobileAgentFeedRow>?
        >
    with $Provider<List<MobileAgentFeedRow>?> {
  /// Null with a Host that does not keep finished turns for phones.
  MobileAgentFeedRowsProvider._({
    required MobileAgentFeedRowsFamily super.from,
    required String super.argument,
  }) : super(
         retry: null,
         name: r'mobileAgentFeedRowsProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$mobileAgentFeedRowsHash();

  @override
  String toString() {
    return r'mobileAgentFeedRowsProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  $ProviderElement<List<MobileAgentFeedRow>?> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  List<MobileAgentFeedRow>? create(Ref ref) {
    final argument = this.argument as String;
    return mobileAgentFeedRows(ref, argument);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(List<MobileAgentFeedRow>? value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<List<MobileAgentFeedRow>?>(value),
    );
  }

  @override
  bool operator ==(Object other) {
    return other is MobileAgentFeedRowsProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$mobileAgentFeedRowsHash() =>
    r'0f2f633c4bdef904425da760398186f63adc1f94';

/// Null with a Host that does not keep finished turns for phones.

final class MobileAgentFeedRowsFamily extends $Family
    with $FunctionalFamilyOverride<List<MobileAgentFeedRow>?, String> {
  MobileAgentFeedRowsFamily._()
    : super(
        retry: null,
        name: r'mobileAgentFeedRowsProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// Null with a Host that does not keep finished turns for phones.

  MobileAgentFeedRowsProvider call(String hostId) =>
      MobileAgentFeedRowsProvider._(argument: hostId, from: this);

  @override
  String toString() => r'mobileAgentFeedRowsProvider';
}

/// How many Agents want attention, for the badge of the Agents page.

@ProviderFor(mobileAgentAttentionCount)
final mobileAgentAttentionCountProvider = MobileAgentAttentionCountFamily._();

/// How many Agents want attention, for the badge of the Agents page.

final class MobileAgentAttentionCountProvider
    extends $FunctionalProvider<int, int, int>
    with $Provider<int> {
  /// How many Agents want attention, for the badge of the Agents page.
  MobileAgentAttentionCountProvider._({
    required MobileAgentAttentionCountFamily super.from,
    required String super.argument,
  }) : super(
         retry: null,
         name: r'mobileAgentAttentionCountProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$mobileAgentAttentionCountHash();

  @override
  String toString() {
    return r'mobileAgentAttentionCountProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  $ProviderElement<int> $createElement($ProviderPointer pointer) =>
      $ProviderElement(pointer);

  @override
  int create(Ref ref) {
    final argument = this.argument as String;
    return mobileAgentAttentionCount(ref, argument);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(int value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<int>(value),
    );
  }

  @override
  bool operator ==(Object other) {
    return other is MobileAgentAttentionCountProvider &&
        other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$mobileAgentAttentionCountHash() =>
    r'38b2347504a3e2d7b96e887b167fea2ab9dcb73f';

/// How many Agents want attention, for the badge of the Agents page.

final class MobileAgentAttentionCountFamily extends $Family
    with $FunctionalFamilyOverride<int, String> {
  MobileAgentAttentionCountFamily._()
    : super(
        retry: null,
        name: r'mobileAgentAttentionCountProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// How many Agents want attention, for the badge of the Agents page.

  MobileAgentAttentionCountProvider call(String hostId) =>
      MobileAgentAttentionCountProvider._(argument: hostId, from: this);

  @override
  String toString() => r'mobileAgentAttentionCountProvider';
}
