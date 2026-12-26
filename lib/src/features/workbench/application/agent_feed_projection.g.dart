// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'agent_feed_projection.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// Null while the Host keeps no activity.

@ProviderFor(agentFeedRows)
final agentFeedRowsProvider = AgentFeedRowsProvider._();

/// Null while the Host keeps no activity.

final class AgentFeedRowsProvider
    extends
        $FunctionalProvider<
          List<AgentFeedRow>?,
          List<AgentFeedRow>?,
          List<AgentFeedRow>?
        >
    with $Provider<List<AgentFeedRow>?> {
  /// Null while the Host keeps no activity.
  AgentFeedRowsProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'agentFeedRowsProvider',
        isAutoDispose: true,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$agentFeedRowsHash();

  @$internal
  @override
  $ProviderElement<List<AgentFeedRow>?> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  List<AgentFeedRow>? create(Ref ref) {
    return agentFeedRows(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(List<AgentFeedRow>? value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<List<AgentFeedRow>?>(value),
    );
  }
}

String _$agentFeedRowsHash() => r'e78d5d64e53b806564940a78b87e999153eccb7c';

/// How many Agents wait for the user or have a result nobody has seen.

@ProviderFor(agentFeedAttentionCount)
final agentFeedAttentionCountProvider = AgentFeedAttentionCountProvider._();

/// How many Agents wait for the user or have a result nobody has seen.

final class AgentFeedAttentionCountProvider
    extends $FunctionalProvider<int, int, int>
    with $Provider<int> {
  /// How many Agents wait for the user or have a result nobody has seen.
  AgentFeedAttentionCountProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'agentFeedAttentionCountProvider',
        isAutoDispose: true,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$agentFeedAttentionCountHash();

  @$internal
  @override
  $ProviderElement<int> $createElement($ProviderPointer pointer) =>
      $ProviderElement(pointer);

  @override
  int create(Ref ref) {
    return agentFeedAttentionCount(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(int value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<int>(value),
    );
  }
}

String _$agentFeedAttentionCountHash() =>
    r'39a5870d6dd04713e88edb5a8aed410c06f3659e';

/// Whether the Agents page shows its status columns instead of the list. Kept
/// while the page is closed; without a list from the Host it always does.

@ProviderFor(GlobalAgentBoardView)
final globalAgentBoardViewProvider = GlobalAgentBoardViewProvider._();

/// Whether the Agents page shows its status columns instead of the list. Kept
/// while the page is closed; without a list from the Host it always does.
final class GlobalAgentBoardViewProvider
    extends $NotifierProvider<GlobalAgentBoardView, bool> {
  /// Whether the Agents page shows its status columns instead of the list. Kept
  /// while the page is closed; without a list from the Host it always does.
  GlobalAgentBoardViewProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'globalAgentBoardViewProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$globalAgentBoardViewHash();

  @$internal
  @override
  GlobalAgentBoardView create() => GlobalAgentBoardView();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(bool value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<bool>(value),
    );
  }
}

String _$globalAgentBoardViewHash() =>
    r'b45b11b131d44d329a50c550a5c814ae84fd1506';

/// Whether the Agents page shows its status columns instead of the list. Kept
/// while the page is closed; without a list from the Host it always does.

abstract class _$GlobalAgentBoardView extends $Notifier<bool> {
  bool build();
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref = this.ref as $Ref<bool, bool>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<bool, bool>,
              bool,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, build);
  }
}
