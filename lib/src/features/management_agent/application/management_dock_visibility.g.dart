// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'management_dock_visibility.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning

@ProviderFor(ManagementDockVisibility)
final managementDockVisibilityProvider = ManagementDockVisibilityProvider._();

final class ManagementDockVisibilityProvider
    extends $NotifierProvider<ManagementDockVisibility, ManagementDockState> {
  ManagementDockVisibilityProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'managementDockVisibilityProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$managementDockVisibilityHash();

  @$internal
  @override
  ManagementDockVisibility create() => ManagementDockVisibility();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(ManagementDockState value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<ManagementDockState>(value),
    );
  }
}

String _$managementDockVisibilityHash() =>
    r'803ac2311fe9e8c11b0984043938a73f1b0ef4c6';

abstract class _$ManagementDockVisibility
    extends $Notifier<ManagementDockState> {
  ManagementDockState build();
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref = this.ref as $Ref<ManagementDockState, ManagementDockState>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<ManagementDockState, ManagementDockState>,
              ManagementDockState,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, build);
  }
}
