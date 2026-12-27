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

String _$hostCatalogHash() => r'f0c42340ce8e2c8cec0c83cf690aa95cbd75c765';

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

String _$terminalTabsHash() => r'3790845d3a76918098baa49694792946cbef8bfc';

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

/// Agents this Host can start, or null when it cannot start any.

@ProviderFor(agentChoices)
final agentChoicesProvider = AgentChoicesFamily._();

/// Agents this Host can start, or null when it cannot start any.

final class AgentChoicesProvider
    extends
        $FunctionalProvider<
          AsyncValue<MobileAgentTerminalCatalog?>,
          MobileAgentTerminalCatalog?,
          FutureOr<MobileAgentTerminalCatalog?>
        >
    with
        $FutureModifier<MobileAgentTerminalCatalog?>,
        $FutureProvider<MobileAgentTerminalCatalog?> {
  /// Agents this Host can start, or null when it cannot start any.
  AgentChoicesProvider._({
    required AgentChoicesFamily super.from,
    required String super.argument,
  }) : super(
         retry: neverRetry,
         name: r'agentChoicesProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$agentChoicesHash();

  @override
  String toString() {
    return r'agentChoicesProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  $FutureProviderElement<MobileAgentTerminalCatalog?> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<MobileAgentTerminalCatalog?> create(Ref ref) {
    final argument = this.argument as String;
    return agentChoices(ref, argument);
  }

  @override
  bool operator ==(Object other) {
    return other is AgentChoicesProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$agentChoicesHash() => r'f55b66293da075a2bf9b582896af18f0475a8b62';

/// Agents this Host can start, or null when it cannot start any.

final class AgentChoicesFamily extends $Family
    with
        $FunctionalFamilyOverride<
          FutureOr<MobileAgentTerminalCatalog?>,
          String
        > {
  AgentChoicesFamily._()
    : super(
        retry: neverRetry,
        name: r'agentChoicesProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// Agents this Host can start, or null when it cannot start any.

  AgentChoicesProvider call(String runtimeId) =>
      AgentChoicesProvider._(argument: runtimeId, from: this);

  @override
  String toString() => r'agentChoicesProvider';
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
    r'd6a46ce3cec5e87ff464e6f482529aff83efbc64';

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

/// Null when the Host cannot synchronize this workspace.

@ProviderFor(workspaceSyncState)
final workspaceSyncStateProvider = WorkspaceSyncStateFamily._();

/// Null when the Host cannot synchronize this workspace.

final class WorkspaceSyncStateProvider
    extends
        $FunctionalProvider<
          AsyncValue<MobileGitSyncState?>,
          MobileGitSyncState?,
          FutureOr<MobileGitSyncState?>
        >
    with
        $FutureModifier<MobileGitSyncState?>,
        $FutureProvider<MobileGitSyncState?> {
  /// Null when the Host cannot synchronize this workspace.
  WorkspaceSyncStateProvider._({
    required WorkspaceSyncStateFamily super.from,
    required (String, String) super.argument,
  }) : super(
         retry: neverRetry,
         name: r'workspaceSyncStateProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$workspaceSyncStateHash();

  @override
  String toString() {
    return r'workspaceSyncStateProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  $FutureProviderElement<MobileGitSyncState?> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<MobileGitSyncState?> create(Ref ref) {
    final argument = this.argument as (String, String);
    return workspaceSyncState(ref, argument.$1, argument.$2);
  }

  @override
  bool operator ==(Object other) {
    return other is WorkspaceSyncStateProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$workspaceSyncStateHash() =>
    r'7780301b908a4e0d8f0921a2706308f2b6732b9c';

/// Null when the Host cannot synchronize this workspace.

final class WorkspaceSyncStateFamily extends $Family
    with
        $FunctionalFamilyOverride<
          FutureOr<MobileGitSyncState?>,
          (String, String)
        > {
  WorkspaceSyncStateFamily._()
    : super(
        retry: neverRetry,
        name: r'workspaceSyncStateProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// Null when the Host cannot synchronize this workspace.

  WorkspaceSyncStateProvider call(String runtimeId, String workspaceId) =>
      WorkspaceSyncStateProvider._(
        argument: (runtimeId, workspaceId),
        from: this,
      );

  @override
  String toString() => r'workspaceSyncStateProvider';
}

/// One folder of the workspace, folders first.

@ProviderFor(workspaceDirectory)
final workspaceDirectoryProvider = WorkspaceDirectoryFamily._();

/// One folder of the workspace, folders first.

final class WorkspaceDirectoryProvider
    extends
        $FunctionalProvider<
          AsyncValue<List<MobileWorkspaceDirectoryEntry>>,
          List<MobileWorkspaceDirectoryEntry>,
          FutureOr<List<MobileWorkspaceDirectoryEntry>>
        >
    with
        $FutureModifier<List<MobileWorkspaceDirectoryEntry>>,
        $FutureProvider<List<MobileWorkspaceDirectoryEntry>> {
  /// One folder of the workspace, folders first.
  WorkspaceDirectoryProvider._({
    required WorkspaceDirectoryFamily super.from,
    required (String, String, String) super.argument,
  }) : super(
         retry: neverRetry,
         name: r'workspaceDirectoryProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$workspaceDirectoryHash();

  @override
  String toString() {
    return r'workspaceDirectoryProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  $FutureProviderElement<List<MobileWorkspaceDirectoryEntry>> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<List<MobileWorkspaceDirectoryEntry>> create(Ref ref) {
    final argument = this.argument as (String, String, String);
    return workspaceDirectory(ref, argument.$1, argument.$2, argument.$3);
  }

  @override
  bool operator ==(Object other) {
    return other is WorkspaceDirectoryProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$workspaceDirectoryHash() =>
    r'e47ada28a3551881b12e62d71dc6587428576278';

/// One folder of the workspace, folders first.

final class WorkspaceDirectoryFamily extends $Family
    with
        $FunctionalFamilyOverride<
          FutureOr<List<MobileWorkspaceDirectoryEntry>>,
          (String, String, String)
        > {
  WorkspaceDirectoryFamily._()
    : super(
        retry: neverRetry,
        name: r'workspaceDirectoryProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// One folder of the workspace, folders first.

  WorkspaceDirectoryProvider call(
    String runtimeId,
    String workspaceId,
    String relativePath,
  ) => WorkspaceDirectoryProvider._(
    argument: (runtimeId, workspaceId, relativePath),
    from: this,
  );

  @override
  String toString() => r'workspaceDirectoryProvider';
}

@ProviderFor(workspaceFileText)
final workspaceFileTextProvider = WorkspaceFileTextFamily._();

final class WorkspaceFileTextProvider
    extends
        $FunctionalProvider<
          AsyncValue<MobileWorkspaceTextPreview>,
          MobileWorkspaceTextPreview,
          FutureOr<MobileWorkspaceTextPreview>
        >
    with
        $FutureModifier<MobileWorkspaceTextPreview>,
        $FutureProvider<MobileWorkspaceTextPreview> {
  WorkspaceFileTextProvider._({
    required WorkspaceFileTextFamily super.from,
    required (String, String, String) super.argument,
  }) : super(
         retry: neverRetry,
         name: r'workspaceFileTextProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$workspaceFileTextHash();

  @override
  String toString() {
    return r'workspaceFileTextProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  $FutureProviderElement<MobileWorkspaceTextPreview> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<MobileWorkspaceTextPreview> create(Ref ref) {
    final argument = this.argument as (String, String, String);
    return workspaceFileText(ref, argument.$1, argument.$2, argument.$3);
  }

  @override
  bool operator ==(Object other) {
    return other is WorkspaceFileTextProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$workspaceFileTextHash() => r'ba015da047a7df498cbbab5e836ee9b47f54a61c';

final class WorkspaceFileTextFamily extends $Family
    with
        $FunctionalFamilyOverride<
          FutureOr<MobileWorkspaceTextPreview>,
          (String, String, String)
        > {
  WorkspaceFileTextFamily._()
    : super(
        retry: neverRetry,
        name: r'workspaceFileTextProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  WorkspaceFileTextProvider call(
    String runtimeId,
    String workspaceId,
    String relativePath,
  ) => WorkspaceFileTextProvider._(
    argument: (runtimeId, workspaceId, relativePath),
    from: this,
  );

  @override
  String toString() => r'workspaceFileTextProvider';
}

@ProviderFor(workspaceFileChanges)
final workspaceFileChangesProvider = WorkspaceFileChangesFamily._();

final class WorkspaceFileChangesProvider
    extends
        $FunctionalProvider<
          AsyncValue<({String patch, bool truncated})>,
          ({String patch, bool truncated}),
          FutureOr<({String patch, bool truncated})>
        >
    with
        $FutureModifier<({String patch, bool truncated})>,
        $FutureProvider<({String patch, bool truncated})> {
  WorkspaceFileChangesProvider._({
    required WorkspaceFileChangesFamily super.from,
    required (String, String, WorkbenchDocument, {bool wholeFile})
    super.argument,
  }) : super(
         retry: neverRetry,
         name: r'workspaceFileChangesProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$workspaceFileChangesHash();

  @override
  String toString() {
    return r'workspaceFileChangesProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  $FutureProviderElement<({String patch, bool truncated})> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<({String patch, bool truncated})> create(Ref ref) {
    final argument =
        this.argument as (String, String, WorkbenchDocument, {bool wholeFile});
    return workspaceFileChanges(
      ref,
      argument.$1,
      argument.$2,
      argument.$3,
      wholeFile: argument.wholeFile,
    );
  }

  @override
  bool operator ==(Object other) {
    return other is WorkspaceFileChangesProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$workspaceFileChangesHash() =>
    r'ccb8917f703ea02887f7b93155e9ca88c71513b0';

final class WorkspaceFileChangesFamily extends $Family
    with
        $FunctionalFamilyOverride<
          FutureOr<({String patch, bool truncated})>,
          (String, String, WorkbenchDocument, {bool wholeFile})
        > {
  WorkspaceFileChangesFamily._()
    : super(
        retry: neverRetry,
        name: r'workspaceFileChangesProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  WorkspaceFileChangesProvider call(
    String runtimeId,
    String workspaceId,
    WorkbenchDocument document, {
    bool wholeFile = false,
  }) => WorkspaceFileChangesProvider._(
    argument: (runtimeId, workspaceId, document, wholeFile: wholeFile),
    from: this,
  );

  @override
  String toString() => r'workspaceFileChangesProvider';
}

/// The Host's list of file names, kept while a search is open.

@ProviderFor(workspaceFileIndex)
final workspaceFileIndexProvider = WorkspaceFileIndexFamily._();

/// The Host's list of file names, kept while a search is open.

final class WorkspaceFileIndexProvider
    extends
        $FunctionalProvider<
          AsyncValue<MobileWorkspaceQuickOpenSession>,
          MobileWorkspaceQuickOpenSession,
          FutureOr<MobileWorkspaceQuickOpenSession>
        >
    with
        $FutureModifier<MobileWorkspaceQuickOpenSession>,
        $FutureProvider<MobileWorkspaceQuickOpenSession> {
  /// The Host's list of file names, kept while a search is open.
  WorkspaceFileIndexProvider._({
    required WorkspaceFileIndexFamily super.from,
    required (String, String) super.argument,
  }) : super(
         retry: neverRetry,
         name: r'workspaceFileIndexProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$workspaceFileIndexHash();

  @override
  String toString() {
    return r'workspaceFileIndexProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  $FutureProviderElement<MobileWorkspaceQuickOpenSession> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<MobileWorkspaceQuickOpenSession> create(Ref ref) {
    final argument = this.argument as (String, String);
    return workspaceFileIndex(ref, argument.$1, argument.$2);
  }

  @override
  bool operator ==(Object other) {
    return other is WorkspaceFileIndexProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$workspaceFileIndexHash() =>
    r'c0f7fbc855e68c66e6a4b5403d7924467c3aa57c';

/// The Host's list of file names, kept while a search is open.

final class WorkspaceFileIndexFamily extends $Family
    with
        $FunctionalFamilyOverride<
          FutureOr<MobileWorkspaceQuickOpenSession>,
          (String, String)
        > {
  WorkspaceFileIndexFamily._()
    : super(
        retry: neverRetry,
        name: r'workspaceFileIndexProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// The Host's list of file names, kept while a search is open.

  WorkspaceFileIndexProvider call(String runtimeId, String workspaceId) =>
      WorkspaceFileIndexProvider._(
        argument: (runtimeId, workspaceId),
        from: this,
      );

  @override
  String toString() => r'workspaceFileIndexProvider';
}

@ProviderFor(workspaceFileSearch)
final workspaceFileSearchProvider = WorkspaceFileSearchFamily._();

final class WorkspaceFileSearchProvider
    extends
        $FunctionalProvider<
          AsyncValue<List<MobileWorkspaceQuickOpenMatch>>,
          List<MobileWorkspaceQuickOpenMatch>,
          FutureOr<List<MobileWorkspaceQuickOpenMatch>>
        >
    with
        $FutureModifier<List<MobileWorkspaceQuickOpenMatch>>,
        $FutureProvider<List<MobileWorkspaceQuickOpenMatch>> {
  WorkspaceFileSearchProvider._({
    required WorkspaceFileSearchFamily super.from,
    required (String, String, String) super.argument,
  }) : super(
         retry: neverRetry,
         name: r'workspaceFileSearchProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$workspaceFileSearchHash();

  @override
  String toString() {
    return r'workspaceFileSearchProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  $FutureProviderElement<List<MobileWorkspaceQuickOpenMatch>> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<List<MobileWorkspaceQuickOpenMatch>> create(Ref ref) {
    final argument = this.argument as (String, String, String);
    return workspaceFileSearch(ref, argument.$1, argument.$2, argument.$3);
  }

  @override
  bool operator ==(Object other) {
    return other is WorkspaceFileSearchProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$workspaceFileSearchHash() =>
    r'fc36427bedd9af2a34ffe1273185ed8e090ec831';

final class WorkspaceFileSearchFamily extends $Family
    with
        $FunctionalFamilyOverride<
          FutureOr<List<MobileWorkspaceQuickOpenMatch>>,
          (String, String, String)
        > {
  WorkspaceFileSearchFamily._()
    : super(
        retry: neverRetry,
        name: r'workspaceFileSearchProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  WorkspaceFileSearchProvider call(
    String runtimeId,
    String workspaceId,
    String query,
  ) => WorkspaceFileSearchProvider._(
    argument: (runtimeId, workspaceId, query),
    from: this,
  );

  @override
  String toString() => r'workspaceFileSearchProvider';
}

/// Re-reads what is on screen when files of the workspace change on the Host.
/// Watch it for as long as the workspace is shown.

@ProviderFor(workspaceFileWatch)
final workspaceFileWatchProvider = WorkspaceFileWatchFamily._();

/// Re-reads what is on screen when files of the workspace change on the Host.
/// Watch it for as long as the workspace is shown.

final class WorkspaceFileWatchProvider
    extends $FunctionalProvider<void, void, void>
    with $Provider<void> {
  /// Re-reads what is on screen when files of the workspace change on the Host.
  /// Watch it for as long as the workspace is shown.
  WorkspaceFileWatchProvider._({
    required WorkspaceFileWatchFamily super.from,
    required (String, String) super.argument,
  }) : super(
         retry: null,
         name: r'workspaceFileWatchProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$workspaceFileWatchHash();

  @override
  String toString() {
    return r'workspaceFileWatchProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  $ProviderElement<void> $createElement($ProviderPointer pointer) =>
      $ProviderElement(pointer);

  @override
  void create(Ref ref) {
    final argument = this.argument as (String, String);
    return workspaceFileWatch(ref, argument.$1, argument.$2);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(void value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<void>(value),
    );
  }

  @override
  bool operator ==(Object other) {
    return other is WorkspaceFileWatchProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$workspaceFileWatchHash() =>
    r'03f24de71883d1058698024fce79702d5a11dcdd';

/// Re-reads what is on screen when files of the workspace change on the Host.
/// Watch it for as long as the workspace is shown.

final class WorkspaceFileWatchFamily extends $Family
    with $FunctionalFamilyOverride<void, (String, String)> {
  WorkspaceFileWatchFamily._()
    : super(
        retry: null,
        name: r'workspaceFileWatchProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// Re-reads what is on screen when files of the workspace change on the Host.
  /// Watch it for as long as the workspace is shown.

  WorkspaceFileWatchProvider call(String runtimeId, String workspaceId) =>
      WorkspaceFileWatchProvider._(
        argument: (runtimeId, workspaceId),
        from: this,
      );

  @override
  String toString() => r'workspaceFileWatchProvider';
}
