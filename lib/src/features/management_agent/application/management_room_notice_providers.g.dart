// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'management_room_notice_providers.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// Shows what the group chat has to tell as desktop notifications, under the
/// setting for those of Agents. Selecting one opens the group chat.

@ProviderFor(managementRoomNoticeCoordinator)
final managementRoomNoticeCoordinatorProvider =
    ManagementRoomNoticeCoordinatorProvider._();

/// Shows what the group chat has to tell as desktop notifications, under the
/// setting for those of Agents. Selecting one opens the group chat.

final class ManagementRoomNoticeCoordinatorProvider
    extends $FunctionalProvider<void, void, void>
    with $Provider<void> {
  /// Shows what the group chat has to tell as desktop notifications, under the
  /// setting for those of Agents. Selecting one opens the group chat.
  ManagementRoomNoticeCoordinatorProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'managementRoomNoticeCoordinatorProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$managementRoomNoticeCoordinatorHash();

  @$internal
  @override
  $ProviderElement<void> $createElement($ProviderPointer pointer) =>
      $ProviderElement(pointer);

  @override
  void create(Ref ref) {
    return managementRoomNoticeCoordinator(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(void value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<void>(value),
    );
  }
}

String _$managementRoomNoticeCoordinatorHash() =>
    r'6bb65305a48b9e252b8d0ce983f8057daa452160';
