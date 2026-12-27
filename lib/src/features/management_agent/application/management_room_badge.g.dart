// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'management_room_badge.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// What the pinned group chat counts: new messages, or the workers that wait
/// for the user when those are more. Asked again only when the Host says that
/// something changed.

@ProviderFor(ManagementRoomBadge)
final managementRoomBadgeProvider = ManagementRoomBadgeProvider._();

/// What the pinned group chat counts: new messages, or the workers that wait
/// for the user when those are more. Asked again only when the Host says that
/// something changed.
final class ManagementRoomBadgeProvider
    extends $NotifierProvider<ManagementRoomBadge, int> {
  /// What the pinned group chat counts: new messages, or the workers that wait
  /// for the user when those are more. Asked again only when the Host says that
  /// something changed.
  ManagementRoomBadgeProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'managementRoomBadgeProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$managementRoomBadgeHash();

  @$internal
  @override
  ManagementRoomBadge create() => ManagementRoomBadge();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(int value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<int>(value),
    );
  }
}

String _$managementRoomBadgeHash() =>
    r'f8cb908108f0959b5e5faebada602bcb5b5a8543';

/// What the pinned group chat counts: new messages, or the workers that wait
/// for the user when those are more. Asked again only when the Host says that
/// something changed.

abstract class _$ManagementRoomBadge extends $Notifier<int> {
  int build();
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref = this.ref as $Ref<int, int>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<int, int>,
              int,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, build);
  }
}
