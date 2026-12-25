// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'host_connection.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// The live client of one Host. A lost transport reconnects with backoff.

@ProviderFor(HostConnection)
final hostConnectionProvider = HostConnectionFamily._();

/// The live client of one Host. A lost transport reconnects with backoff.
final class HostConnectionProvider
    extends $AsyncNotifierProvider<HostConnection, MobileRuntimeClient> {
  /// The live client of one Host. A lost transport reconnects with backoff.
  HostConnectionProvider._({
    required HostConnectionFamily super.from,
    required String super.argument,
  }) : super(
         retry: neverRetry,
         name: r'hostConnectionProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$hostConnectionHash();

  @override
  String toString() {
    return r'hostConnectionProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  HostConnection create() => HostConnection();

  @override
  bool operator ==(Object other) {
    return other is HostConnectionProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$hostConnectionHash() => r'099aaecd31634664275bd3e9fb5ed6b78d0aedb7';

/// The live client of one Host. A lost transport reconnects with backoff.

final class HostConnectionFamily extends $Family
    with
        $ClassFamilyOverride<
          HostConnection,
          AsyncValue<MobileRuntimeClient>,
          MobileRuntimeClient,
          FutureOr<MobileRuntimeClient>,
          String
        > {
  HostConnectionFamily._()
    : super(
        retry: neverRetry,
        name: r'hostConnectionProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// The live client of one Host. A lost transport reconnects with backoff.

  HostConnectionProvider call(String runtimeId) =>
      HostConnectionProvider._(argument: runtimeId, from: this);

  @override
  String toString() => r'hostConnectionProvider';
}

/// The live client of one Host. A lost transport reconnects with backoff.

abstract class _$HostConnection extends $AsyncNotifier<MobileRuntimeClient> {
  late final _$args = ref.$arg as String;
  String get runtimeId => _$args;

  FutureOr<MobileRuntimeClient> build(String runtimeId);
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref =
        this.ref as $Ref<AsyncValue<MobileRuntimeClient>, MobileRuntimeClient>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<AsyncValue<MobileRuntimeClient>, MobileRuntimeClient>,
              AsyncValue<MobileRuntimeClient>,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, () => build(_$args));
  }
}

@ProviderFor(hostCatalog)
final hostCatalogProvider = HostCatalogFamily._();

final class HostCatalogProvider
    extends
        $FunctionalProvider<
          AsyncValue<HostCatalog>,
          HostCatalog,
          FutureOr<HostCatalog>
        >
    with $FutureModifier<HostCatalog>, $FutureProvider<HostCatalog> {
  HostCatalogProvider._({
    required HostCatalogFamily super.from,
    required String super.argument,
  }) : super(
         retry: neverRetry,
         name: r'hostCatalogProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$hostCatalogHash();

  @override
  String toString() {
    return r'hostCatalogProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  $FutureProviderElement<HostCatalog> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<HostCatalog> create(Ref ref) {
    final argument = this.argument as String;
    return hostCatalog(ref, argument);
  }

  @override
  bool operator ==(Object other) {
    return other is HostCatalogProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$hostCatalogHash() => r'8cd52f3a6b57b23ffa68944620b51bf744fc6a0b';

final class HostCatalogFamily extends $Family
    with $FunctionalFamilyOverride<FutureOr<HostCatalog>, String> {
  HostCatalogFamily._()
    : super(
        retry: neverRetry,
        name: r'hostCatalogProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  HostCatalogProvider call(String runtimeId) =>
      HostCatalogProvider._(argument: runtimeId, from: this);

  @override
  String toString() => r'hostCatalogProvider';
}

@ProviderFor(terminalTabs)
final terminalTabsProvider = TerminalTabsFamily._();

final class TerminalTabsProvider
    extends
        $FunctionalProvider<
          AsyncValue<List<WorkspaceTabSummary>>,
          List<WorkspaceTabSummary>,
          FutureOr<List<WorkspaceTabSummary>>
        >
    with
        $FutureModifier<List<WorkspaceTabSummary>>,
        $FutureProvider<List<WorkspaceTabSummary>> {
  TerminalTabsProvider._({
    required TerminalTabsFamily super.from,
    required (String, String) super.argument,
  }) : super(
         retry: neverRetry,
         name: r'terminalTabsProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$terminalTabsHash();

  @override
  String toString() {
    return r'terminalTabsProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  $FutureProviderElement<List<WorkspaceTabSummary>> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<List<WorkspaceTabSummary>> create(Ref ref) {
    final argument = this.argument as (String, String);
    return terminalTabs(ref, argument.$1, argument.$2);
  }

  @override
  bool operator ==(Object other) {
    return other is TerminalTabsProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$terminalTabsHash() => r'306bcd3d8b54915c902e6b7983c24ed62183dcd8';

final class TerminalTabsFamily extends $Family
    with
        $FunctionalFamilyOverride<
          FutureOr<List<WorkspaceTabSummary>>,
          (String, String)
        > {
  TerminalTabsFamily._()
    : super(
        retry: neverRetry,
        name: r'terminalTabsProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  TerminalTabsProvider call(String runtimeId, String workspaceId) =>
      TerminalTabsProvider._(argument: (runtimeId, workspaceId), from: this);

  @override
  String toString() => r'terminalTabsProvider';
}

@ProviderFor(workspaceGitStatus)
final workspaceGitStatusProvider = WorkspaceGitStatusFamily._();

final class WorkspaceGitStatusProvider
    extends
        $FunctionalProvider<
          AsyncValue<MobileWorkspaceGitStatus>,
          MobileWorkspaceGitStatus,
          FutureOr<MobileWorkspaceGitStatus>
        >
    with
        $FutureModifier<MobileWorkspaceGitStatus>,
        $FutureProvider<MobileWorkspaceGitStatus> {
  WorkspaceGitStatusProvider._({
    required WorkspaceGitStatusFamily super.from,
    required (String, String) super.argument,
  }) : super(
         retry: neverRetry,
         name: r'workspaceGitStatusProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$workspaceGitStatusHash();

  @override
  String toString() {
    return r'workspaceGitStatusProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  $FutureProviderElement<MobileWorkspaceGitStatus> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<MobileWorkspaceGitStatus> create(Ref ref) {
    final argument = this.argument as (String, String);
    return workspaceGitStatus(ref, argument.$1, argument.$2);
  }

  @override
  bool operator ==(Object other) {
    return other is WorkspaceGitStatusProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$workspaceGitStatusHash() =>
    r'b03093a3ce2290d6dc5fa3299fd83fbfb7542e22';

final class WorkspaceGitStatusFamily extends $Family
    with
        $FunctionalFamilyOverride<
          FutureOr<MobileWorkspaceGitStatus>,
          (String, String)
        > {
  WorkspaceGitStatusFamily._()
    : super(
        retry: neverRetry,
        name: r'workspaceGitStatusProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  WorkspaceGitStatusProvider call(String runtimeId, String workspaceId) =>
      WorkspaceGitStatusProvider._(
        argument: (runtimeId, workspaceId),
        from: this,
      );

  @override
  String toString() => r'workspaceGitStatusProvider';
}
