// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'mobile_editor_autosave_controller.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning

@ProviderFor(mobileEditorAutosaveRepository)
final mobileEditorAutosaveRepositoryProvider =
    MobileEditorAutosaveRepositoryProvider._();

final class MobileEditorAutosaveRepositoryProvider
    extends
        $FunctionalProvider<
          MobileEditorAutosaveRepository,
          MobileEditorAutosaveRepository,
          MobileEditorAutosaveRepository
        >
    with $Provider<MobileEditorAutosaveRepository> {
  MobileEditorAutosaveRepositoryProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'mobileEditorAutosaveRepositoryProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$mobileEditorAutosaveRepositoryHash();

  @$internal
  @override
  $ProviderElement<MobileEditorAutosaveRepository> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  MobileEditorAutosaveRepository create(Ref ref) {
    return mobileEditorAutosaveRepository(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(MobileEditorAutosaveRepository value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<MobileEditorAutosaveRepository>(
        value,
      ),
    );
  }
}

String _$mobileEditorAutosaveRepositoryHash() =>
    r'a999f1b2992a5aa481c5a53048f9c136352b155b';

@ProviderFor(MobileEditorAutosaveController)
final mobileEditorAutosaveControllerProvider =
    MobileEditorAutosaveControllerProvider._();

final class MobileEditorAutosaveControllerProvider
    extends
        $AsyncNotifierProvider<
          MobileEditorAutosaveController,
          MobileEditorAutosavePrefs
        > {
  MobileEditorAutosaveControllerProvider._()
    : super(
        from: null,
        argument: null,
        retry: _noRetry,
        name: r'mobileEditorAutosaveControllerProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$mobileEditorAutosaveControllerHash();

  @$internal
  @override
  MobileEditorAutosaveController create() => MobileEditorAutosaveController();
}

String _$mobileEditorAutosaveControllerHash() =>
    r'9708efce821a5d893651d41ca5a610de94706b55';

abstract class _$MobileEditorAutosaveController
    extends $AsyncNotifier<MobileEditorAutosavePrefs> {
  FutureOr<MobileEditorAutosavePrefs> build();
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref =
        this.ref
            as $Ref<
              AsyncValue<MobileEditorAutosavePrefs>,
              MobileEditorAutosavePrefs
            >;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<
                AsyncValue<MobileEditorAutosavePrefs>,
                MobileEditorAutosavePrefs
              >,
              AsyncValue<MobileEditorAutosavePrefs>,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, build);
  }
}
