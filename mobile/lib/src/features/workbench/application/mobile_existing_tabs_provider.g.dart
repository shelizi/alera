// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'mobile_existing_tabs_provider.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// The catalog remains on-demand. A mounted view tracks invalidations, but
/// events alone never start a scan. Explicit refresh/reconnect performs a full
/// scan; returning to a retained view can reconcile only changed workspaces.

@ProviderFor(MobileExistingTabs)
final mobileExistingTabsProvider = MobileExistingTabsFamily._();

/// The catalog remains on-demand. A mounted view tracks invalidations, but
/// events alone never start a scan. Explicit refresh/reconnect performs a full
/// scan; returning to a retained view can reconcile only changed workspaces.
final class MobileExistingTabsProvider
    extends
        $AsyncNotifierProvider<MobileExistingTabs, MobileExistingTabsCatalog> {
  /// The catalog remains on-demand. A mounted view tracks invalidations, but
  /// events alone never start a scan. Explicit refresh/reconnect performs a full
  /// scan; returning to a retained view can reconcile only changed workspaces.
  MobileExistingTabsProvider._({
    required MobileExistingTabsFamily super.from,
    required String super.argument,
  }) : super(
         retry: null,
         name: r'mobileExistingTabsProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$mobileExistingTabsHash();

  @override
  String toString() {
    return r'mobileExistingTabsProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  MobileExistingTabs create() => MobileExistingTabs();

  @override
  bool operator ==(Object other) {
    return other is MobileExistingTabsProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$mobileExistingTabsHash() =>
    r'4266b2aafc5eae934504c169918bbd9fa26c9b12';

/// The catalog remains on-demand. A mounted view tracks invalidations, but
/// events alone never start a scan. Explicit refresh/reconnect performs a full
/// scan; returning to a retained view can reconcile only changed workspaces.

final class MobileExistingTabsFamily extends $Family
    with
        $ClassFamilyOverride<
          MobileExistingTabs,
          AsyncValue<MobileExistingTabsCatalog>,
          MobileExistingTabsCatalog,
          FutureOr<MobileExistingTabsCatalog>,
          String
        > {
  MobileExistingTabsFamily._()
    : super(
        retry: null,
        name: r'mobileExistingTabsProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// The catalog remains on-demand. A mounted view tracks invalidations, but
  /// events alone never start a scan. Explicit refresh/reconnect performs a full
  /// scan; returning to a retained view can reconcile only changed workspaces.

  MobileExistingTabsProvider call(String hostId) =>
      MobileExistingTabsProvider._(argument: hostId, from: this);

  @override
  String toString() => r'mobileExistingTabsProvider';
}

/// The catalog remains on-demand. A mounted view tracks invalidations, but
/// events alone never start a scan. Explicit refresh/reconnect performs a full
/// scan; returning to a retained view can reconcile only changed workspaces.

abstract class _$MobileExistingTabs
    extends $AsyncNotifier<MobileExistingTabsCatalog> {
  late final _$args = ref.$arg as String;
  String get hostId => _$args;

  FutureOr<MobileExistingTabsCatalog> build(String hostId);
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref =
        this.ref
            as $Ref<
              AsyncValue<MobileExistingTabsCatalog>,
              MobileExistingTabsCatalog
            >;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<
                AsyncValue<MobileExistingTabsCatalog>,
                MobileExistingTabsCatalog
              >,
              AsyncValue<MobileExistingTabsCatalog>,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, () => build(_$args));
  }
}
