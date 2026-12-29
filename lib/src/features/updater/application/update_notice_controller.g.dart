// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'update_notice_controller.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// Owns the notice that offers an update Alera can install by itself.
///
/// It outlives the update state it comes from: the recurring check clears and
/// replaces that state while the notice is still on screen, and a failure of
/// the installation must stay readable until the user acts on it.

@ProviderFor(AleraUpdateNoticeController)
final aleraUpdateNoticeControllerProvider =
    AleraUpdateNoticeControllerProvider._();

/// Owns the notice that offers an update Alera can install by itself.
///
/// It outlives the update state it comes from: the recurring check clears and
/// replaces that state while the notice is still on screen, and a failure of
/// the installation must stay readable until the user acts on it.
final class AleraUpdateNoticeControllerProvider
    extends $NotifierProvider<AleraUpdateNoticeController, AleraUpdateNotice?> {
  /// Owns the notice that offers an update Alera can install by itself.
  ///
  /// It outlives the update state it comes from: the recurring check clears and
  /// replaces that state while the notice is still on screen, and a failure of
  /// the installation must stay readable until the user acts on it.
  AleraUpdateNoticeControllerProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'aleraUpdateNoticeControllerProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$aleraUpdateNoticeControllerHash();

  @$internal
  @override
  AleraUpdateNoticeController create() => AleraUpdateNoticeController();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(AleraUpdateNotice? value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<AleraUpdateNotice?>(value),
    );
  }
}

String _$aleraUpdateNoticeControllerHash() =>
    r'b49b027f45bd27ce1c5c40c3839d4d249abc49e7';

/// Owns the notice that offers an update Alera can install by itself.
///
/// It outlives the update state it comes from: the recurring check clears and
/// replaces that state while the notice is still on screen, and a failure of
/// the installation must stay readable until the user acts on it.

abstract class _$AleraUpdateNoticeController
    extends $Notifier<AleraUpdateNotice?> {
  AleraUpdateNotice? build();
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref = this.ref as $Ref<AleraUpdateNotice?, AleraUpdateNotice?>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<AleraUpdateNotice?, AleraUpdateNotice?>,
              AleraUpdateNotice?,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, build);
  }
}
