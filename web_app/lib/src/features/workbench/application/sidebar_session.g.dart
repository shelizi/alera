// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'sidebar_session.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// What the sidebar keeps until the page is reloaded: the search, and which of
/// the Not Active and Archived groups were opened.

@ProviderFor(SidebarSession)
final sidebarSessionProvider = SidebarSessionFamily._();

/// What the sidebar keeps until the page is reloaded: the search, and which of
/// the Not Active and Archived groups were opened.
final class SidebarSessionProvider
    extends $NotifierProvider<SidebarSession, SidebarSessionState> {
  /// What the sidebar keeps until the page is reloaded: the search, and which of
  /// the Not Active and Archived groups were opened.
  SidebarSessionProvider._({
    required SidebarSessionFamily super.from,
    required String super.argument,
  }) : super(
         retry: null,
         name: r'sidebarSessionProvider',
         isAutoDispose: false,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$sidebarSessionHash();

  @override
  String toString() {
    return r'sidebarSessionProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  SidebarSession create() => SidebarSession();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(SidebarSessionState value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<SidebarSessionState>(value),
    );
  }

  @override
  bool operator ==(Object other) {
    return other is SidebarSessionProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$sidebarSessionHash() => r'3e2c53c740ad4839d7192be8591d045df427d123';

/// What the sidebar keeps until the page is reloaded: the search, and which of
/// the Not Active and Archived groups were opened.

final class SidebarSessionFamily extends $Family
    with
        $ClassFamilyOverride<
          SidebarSession,
          SidebarSessionState,
          SidebarSessionState,
          SidebarSessionState,
          String
        > {
  SidebarSessionFamily._()
    : super(
        retry: null,
        name: r'sidebarSessionProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: false,
      );

  /// What the sidebar keeps until the page is reloaded: the search, and which of
  /// the Not Active and Archived groups were opened.

  SidebarSessionProvider call(String runtimeId) =>
      SidebarSessionProvider._(argument: runtimeId, from: this);

  @override
  String toString() => r'sidebarSessionProvider';
}

/// What the sidebar keeps until the page is reloaded: the search, and which of
/// the Not Active and Archived groups were opened.

abstract class _$SidebarSession extends $Notifier<SidebarSessionState> {
  late final _$args = ref.$arg as String;
  String get runtimeId => _$args;

  SidebarSessionState build(String runtimeId);
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref = this.ref as $Ref<SidebarSessionState, SidebarSessionState>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<SidebarSessionState, SidebarSessionState>,
              SidebarSessionState,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, () => build(_$args));
  }
}

/// The workspaces of one Host in the order they were opened, however that was.

@ProviderFor(WorkspaceNavigation)
final workspaceNavigationProvider = WorkspaceNavigationFamily._();

/// The workspaces of one Host in the order they were opened, however that was.
final class WorkspaceNavigationProvider
    extends $NotifierProvider<WorkspaceNavigation, WorkspaceVisits> {
  /// The workspaces of one Host in the order they were opened, however that was.
  WorkspaceNavigationProvider._({
    required WorkspaceNavigationFamily super.from,
    required String super.argument,
  }) : super(
         retry: null,
         name: r'workspaceNavigationProvider',
         isAutoDispose: false,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$workspaceNavigationHash();

  @override
  String toString() {
    return r'workspaceNavigationProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  WorkspaceNavigation create() => WorkspaceNavigation();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(WorkspaceVisits value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<WorkspaceVisits>(value),
    );
  }

  @override
  bool operator ==(Object other) {
    return other is WorkspaceNavigationProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$workspaceNavigationHash() =>
    r'8fcfd928677079be3dd8b577023507722bb70ef4';

/// The workspaces of one Host in the order they were opened, however that was.

final class WorkspaceNavigationFamily extends $Family
    with
        $ClassFamilyOverride<
          WorkspaceNavigation,
          WorkspaceVisits,
          WorkspaceVisits,
          WorkspaceVisits,
          String
        > {
  WorkspaceNavigationFamily._()
    : super(
        retry: null,
        name: r'workspaceNavigationProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: false,
      );

  /// The workspaces of one Host in the order they were opened, however that was.

  WorkspaceNavigationProvider call(String runtimeId) =>
      WorkspaceNavigationProvider._(argument: runtimeId, from: this);

  @override
  String toString() => r'workspaceNavigationProvider';
}

/// The workspaces of one Host in the order they were opened, however that was.

abstract class _$WorkspaceNavigation extends $Notifier<WorkspaceVisits> {
  late final _$args = ref.$arg as String;
  String get runtimeId => _$args;

  WorkspaceVisits build(String runtimeId);
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref = this.ref as $Ref<WorkspaceVisits, WorkspaceVisits>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<WorkspaceVisits, WorkspaceVisits>,
              WorkspaceVisits,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, () => build(_$args));
  }
}
