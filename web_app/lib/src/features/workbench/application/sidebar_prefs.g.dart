// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'sidebar_prefs.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// Grouping, order and collapsed groups of the sidebar. The Host shares them
/// with the desktop and mobile apps.

@ProviderFor(SidebarPrefs)
final sidebarPrefsProvider = SidebarPrefsFamily._();

/// Grouping, order and collapsed groups of the sidebar. The Host shares them
/// with the desktop and mobile apps.
final class SidebarPrefsProvider
    extends $NotifierProvider<SidebarPrefs, MobileViewPrefs> {
  /// Grouping, order and collapsed groups of the sidebar. The Host shares them
  /// with the desktop and mobile apps.
  SidebarPrefsProvider._({
    required SidebarPrefsFamily super.from,
    required String super.argument,
  }) : super(
         retry: null,
         name: r'sidebarPrefsProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$sidebarPrefsHash();

  @override
  String toString() {
    return r'sidebarPrefsProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  SidebarPrefs create() => SidebarPrefs();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(MobileViewPrefs value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<MobileViewPrefs>(value),
    );
  }

  @override
  bool operator ==(Object other) {
    return other is SidebarPrefsProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$sidebarPrefsHash() => r'f50b3350d639f07cefbb30776f0b1693dc15469b';

/// Grouping, order and collapsed groups of the sidebar. The Host shares them
/// with the desktop and mobile apps.

final class SidebarPrefsFamily extends $Family
    with
        $ClassFamilyOverride<
          SidebarPrefs,
          MobileViewPrefs,
          MobileViewPrefs,
          MobileViewPrefs,
          String
        > {
  SidebarPrefsFamily._()
    : super(
        retry: null,
        name: r'sidebarPrefsProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// Grouping, order and collapsed groups of the sidebar. The Host shares them
  /// with the desktop and mobile apps.

  SidebarPrefsProvider call(String runtimeId) =>
      SidebarPrefsProvider._(argument: runtimeId, from: this);

  @override
  String toString() => r'sidebarPrefsProvider';
}

/// Grouping, order and collapsed groups of the sidebar. The Host shares them
/// with the desktop and mobile apps.

abstract class _$SidebarPrefs extends $Notifier<MobileViewPrefs> {
  late final _$args = ref.$arg as String;
  String get runtimeId => _$args;

  MobileViewPrefs build(String runtimeId);
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref = this.ref as $Ref<MobileViewPrefs, MobileViewPrefs>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<MobileViewPrefs, MobileViewPrefs>,
              MobileViewPrefs,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, () => build(_$args));
  }
}
