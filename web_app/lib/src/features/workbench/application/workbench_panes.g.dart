// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'workbench_panes.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// The splits of one workspace and the tabs in them, kept until the page is
/// reloaded.

@ProviderFor(WorkbenchPanes)
final workbenchPanesProvider = WorkbenchPanesFamily._();

/// The splits of one workspace and the tabs in them, kept until the page is
/// reloaded.
final class WorkbenchPanesProvider
    extends $NotifierProvider<WorkbenchPanes, PaneLayout> {
  /// The splits of one workspace and the tabs in them, kept until the page is
  /// reloaded.
  WorkbenchPanesProvider._({
    required WorkbenchPanesFamily super.from,
    required (String, String) super.argument,
  }) : super(
         retry: null,
         name: r'workbenchPanesProvider',
         isAutoDispose: false,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$workbenchPanesHash();

  @override
  String toString() {
    return r'workbenchPanesProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  WorkbenchPanes create() => WorkbenchPanes();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(PaneLayout value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<PaneLayout>(value),
    );
  }

  @override
  bool operator ==(Object other) {
    return other is WorkbenchPanesProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$workbenchPanesHash() => r'b9e4de158247d8c6fb5cc66a7ad8a11d3d88a2c3';

/// The splits of one workspace and the tabs in them, kept until the page is
/// reloaded.

final class WorkbenchPanesFamily extends $Family
    with
        $ClassFamilyOverride<
          WorkbenchPanes,
          PaneLayout,
          PaneLayout,
          PaneLayout,
          (String, String)
        > {
  WorkbenchPanesFamily._()
    : super(
        retry: null,
        name: r'workbenchPanesProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: false,
      );

  /// The splits of one workspace and the tabs in them, kept until the page is
  /// reloaded.

  WorkbenchPanesProvider call(String runtimeId, String workspaceId) =>
      WorkbenchPanesProvider._(argument: (runtimeId, workspaceId), from: this);

  @override
  String toString() => r'workbenchPanesProvider';
}

/// The splits of one workspace and the tabs in them, kept until the page is
/// reloaded.

abstract class _$WorkbenchPanes extends $Notifier<PaneLayout> {
  late final _$args = ref.$arg as (String, String);
  String get runtimeId => _$args.$1;
  String get workspaceId => _$args.$2;

  PaneLayout build(String runtimeId, String workspaceId);
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref = this.ref as $Ref<PaneLayout, PaneLayout>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<PaneLayout, PaneLayout>,
              PaneLayout,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, () => build(_$args.$1, _$args.$2));
  }
}
