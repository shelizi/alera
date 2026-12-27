// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'agent_quotas.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// What is left of the plans of the Agents, in the desktop's order. Null with
/// a Host that cannot tell.

@ProviderFor(AgentQuotas)
final agentQuotasProvider = AgentQuotasFamily._();

/// What is left of the plans of the Agents, in the desktop's order. Null with
/// a Host that cannot tell.
final class AgentQuotasProvider
    extends $AsyncNotifierProvider<AgentQuotas, List<QuotaSnapshot>?> {
  /// What is left of the plans of the Agents, in the desktop's order. Null with
  /// a Host that cannot tell.
  AgentQuotasProvider._({
    required AgentQuotasFamily super.from,
    required String super.argument,
  }) : super(
         retry: neverRetry,
         name: r'agentQuotasProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$agentQuotasHash();

  @override
  String toString() {
    return r'agentQuotasProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  AgentQuotas create() => AgentQuotas();

  @override
  bool operator ==(Object other) {
    return other is AgentQuotasProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$agentQuotasHash() => r'149ec9e135b19d0bd6b0045aa28c279211908c46';

/// What is left of the plans of the Agents, in the desktop's order. Null with
/// a Host that cannot tell.

final class AgentQuotasFamily extends $Family
    with
        $ClassFamilyOverride<
          AgentQuotas,
          AsyncValue<List<QuotaSnapshot>?>,
          List<QuotaSnapshot>?,
          FutureOr<List<QuotaSnapshot>?>,
          String
        > {
  AgentQuotasFamily._()
    : super(
        retry: neverRetry,
        name: r'agentQuotasProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// What is left of the plans of the Agents, in the desktop's order. Null with
  /// a Host that cannot tell.

  AgentQuotasProvider call(String runtimeId) =>
      AgentQuotasProvider._(argument: runtimeId, from: this);

  @override
  String toString() => r'agentQuotasProvider';
}

/// What is left of the plans of the Agents, in the desktop's order. Null with
/// a Host that cannot tell.

abstract class _$AgentQuotas extends $AsyncNotifier<List<QuotaSnapshot>?> {
  late final _$args = ref.$arg as String;
  String get runtimeId => _$args;

  FutureOr<List<QuotaSnapshot>?> build(String runtimeId);
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref =
        this.ref
            as $Ref<AsyncValue<List<QuotaSnapshot>?>, List<QuotaSnapshot>?>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<
                AsyncValue<List<QuotaSnapshot>?>,
                List<QuotaSnapshot>?
              >,
              AsyncValue<List<QuotaSnapshot>?>,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, () => build(_$args));
  }
}
