// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'management_bot_tabs.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning

@ProviderFor(managementBotTabsRepository)
final managementBotTabsRepositoryProvider =
    ManagementBotTabsRepositoryProvider._();

final class ManagementBotTabsRepositoryProvider
    extends
        $FunctionalProvider<
          ManagementBotTabsRepository,
          ManagementBotTabsRepository,
          ManagementBotTabsRepository
        >
    with $Provider<ManagementBotTabsRepository> {
  ManagementBotTabsRepositoryProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'managementBotTabsRepositoryProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$managementBotTabsRepositoryHash();

  @$internal
  @override
  $ProviderElement<ManagementBotTabsRepository> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  ManagementBotTabsRepository create(Ref ref) {
    return managementBotTabsRepository(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(ManagementBotTabsRepository value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<ManagementBotTabsRepository>(value),
    );
  }
}

String _$managementBotTabsRepositoryHash() =>
    r'815c7808ae2d67d334239448079adad2c022f7a6';

/// Bot chats opened in the main work area of this window. Closing a tab only
/// closes the view: the conversation, its Agent and the draft are untouched.

@ProviderFor(ManagementBotTabs)
final managementBotTabsProvider = ManagementBotTabsProvider._();

/// Bot chats opened in the main work area of this window. Closing a tab only
/// closes the view: the conversation, its Agent and the draft are untouched.
final class ManagementBotTabsProvider
    extends $NotifierProvider<ManagementBotTabs, ManagementBotTabsState> {
  /// Bot chats opened in the main work area of this window. Closing a tab only
  /// closes the view: the conversation, its Agent and the draft are untouched.
  ManagementBotTabsProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'managementBotTabsProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$managementBotTabsHash();

  @$internal
  @override
  ManagementBotTabs create() => ManagementBotTabs();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(ManagementBotTabsState value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<ManagementBotTabsState>(value),
    );
  }
}

String _$managementBotTabsHash() => r'aaa42d64f69cf8d5155d17d976459a3a4646e4dd';

/// Bot chats opened in the main work area of this window. Closing a tab only
/// closes the view: the conversation, its Agent and the draft are untouched.

abstract class _$ManagementBotTabs extends $Notifier<ManagementBotTabsState> {
  ManagementBotTabsState build();
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref =
        this.ref as $Ref<ManagementBotTabsState, ManagementBotTabsState>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<ManagementBotTabsState, ManagementBotTabsState>,
              ManagementBotTabsState,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, build);
  }
}
