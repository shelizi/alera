// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'agent_activity.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// Finished turns by tab, shared with the desktop and mobile apps. Null with a
/// Host that does not keep them.

@ProviderFor(AgentActivity)
final agentActivityProvider = AgentActivityFamily._();

/// Finished turns by tab, shared with the desktop and mobile apps. Null with a
/// Host that does not keep them.
final class AgentActivityProvider
    extends
        $AsyncNotifierProvider<
          AgentActivity,
          Map<String, MobileAgentActivity>?
        > {
  /// Finished turns by tab, shared with the desktop and mobile apps. Null with a
  /// Host that does not keep them.
  AgentActivityProvider._({
    required AgentActivityFamily super.from,
    required String super.argument,
  }) : super(
         retry: neverRetry,
         name: r'agentActivityProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$agentActivityHash();

  @override
  String toString() {
    return r'agentActivityProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  AgentActivity create() => AgentActivity();

  @override
  bool operator ==(Object other) {
    return other is AgentActivityProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$agentActivityHash() => r'f953eaea7494d8bc42dddccdc9b12e5143dadb19';

/// Finished turns by tab, shared with the desktop and mobile apps. Null with a
/// Host that does not keep them.

final class AgentActivityFamily extends $Family
    with
        $ClassFamilyOverride<
          AgentActivity,
          AsyncValue<Map<String, MobileAgentActivity>?>,
          Map<String, MobileAgentActivity>?,
          FutureOr<Map<String, MobileAgentActivity>?>,
          String
        > {
  AgentActivityFamily._()
    : super(
        retry: neverRetry,
        name: r'agentActivityProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// Finished turns by tab, shared with the desktop and mobile apps. Null with a
  /// Host that does not keep them.

  AgentActivityProvider call(String runtimeId) =>
      AgentActivityProvider._(argument: runtimeId, from: this);

  @override
  String toString() => r'agentActivityProvider';
}

/// Finished turns by tab, shared with the desktop and mobile apps. Null with a
/// Host that does not keep them.

abstract class _$AgentActivity
    extends $AsyncNotifier<Map<String, MobileAgentActivity>?> {
  late final _$args = ref.$arg as String;
  String get runtimeId => _$args;

  FutureOr<Map<String, MobileAgentActivity>?> build(String runtimeId);
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref =
        this.ref
            as $Ref<
              AsyncValue<Map<String, MobileAgentActivity>?>,
              Map<String, MobileAgentActivity>?
            >;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<
                AsyncValue<Map<String, MobileAgentActivity>?>,
                Map<String, MobileAgentActivity>?
              >,
              AsyncValue<Map<String, MobileAgentActivity>?>,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, () => build(_$args));
  }
}

/// Every Agent of the Host: open questions, running Agents, then finished work.

@ProviderFor(agentFeed)
final agentFeedProvider = AgentFeedFamily._();

/// Every Agent of the Host: open questions, running Agents, then finished work.

final class AgentFeedProvider
    extends
        $FunctionalProvider<
          List<MobileAgentFeedRow>,
          List<MobileAgentFeedRow>,
          List<MobileAgentFeedRow>
        >
    with $Provider<List<MobileAgentFeedRow>> {
  /// Every Agent of the Host: open questions, running Agents, then finished work.
  AgentFeedProvider._({
    required AgentFeedFamily super.from,
    required String super.argument,
  }) : super(
         retry: null,
         name: r'agentFeedProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$agentFeedHash();

  @override
  String toString() {
    return r'agentFeedProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  $ProviderElement<List<MobileAgentFeedRow>> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  List<MobileAgentFeedRow> create(Ref ref) {
    final argument = this.argument as String;
    return agentFeed(ref, argument);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(List<MobileAgentFeedRow> value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<List<MobileAgentFeedRow>>(value),
    );
  }

  @override
  bool operator ==(Object other) {
    return other is AgentFeedProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$agentFeedHash() => r'cb55aafdb9ab2687d35b3088bf86630e35436909';

/// Every Agent of the Host: open questions, running Agents, then finished work.

final class AgentFeedFamily extends $Family
    with $FunctionalFamilyOverride<List<MobileAgentFeedRow>, String> {
  AgentFeedFamily._()
    : super(
        retry: null,
        name: r'agentFeedProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// Every Agent of the Host: open questions, running Agents, then finished work.

  AgentFeedProvider call(String runtimeId) =>
      AgentFeedProvider._(argument: runtimeId, from: this);

  @override
  String toString() => r'agentFeedProvider';
}

/// How many Agents wait for the user or have a result nobody has seen.

@ProviderFor(agentAttentionCount)
final agentAttentionCountProvider = AgentAttentionCountFamily._();

/// How many Agents wait for the user or have a result nobody has seen.

final class AgentAttentionCountProvider
    extends $FunctionalProvider<int, int, int>
    with $Provider<int> {
  /// How many Agents wait for the user or have a result nobody has seen.
  AgentAttentionCountProvider._({
    required AgentAttentionCountFamily super.from,
    required String super.argument,
  }) : super(
         retry: null,
         name: r'agentAttentionCountProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$agentAttentionCountHash();

  @override
  String toString() {
    return r'agentAttentionCountProvider'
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
    return agentAttentionCount(ref, argument);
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
    return other is AgentAttentionCountProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$agentAttentionCountHash() =>
    r'274e9bcd24e143dc4d4cdd4909a23711fa43150d';

/// How many Agents wait for the user or have a result nobody has seen.

final class AgentAttentionCountFamily extends $Family
    with $FunctionalFamilyOverride<int, String> {
  AgentAttentionCountFamily._()
    : super(
        retry: null,
        name: r'agentAttentionCountProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// How many Agents wait for the user or have a result nobody has seen.

  AgentAttentionCountProvider call(String runtimeId) =>
      AgentAttentionCountProvider._(argument: runtimeId, from: this);

  @override
  String toString() => r'agentAttentionCountProvider';
}
