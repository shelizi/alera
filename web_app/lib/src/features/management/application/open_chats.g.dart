// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'open_chats.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// The Bots of a Host, read again while something shows them. Without access
/// there is nothing in it.

@ProviderFor(managementBots)
final managementBotsProvider = ManagementBotsFamily._();

/// The Bots of a Host, read again while something shows them. Without access
/// there is nothing in it.

final class ManagementBotsProvider
    extends
        $FunctionalProvider<
          Raw<ManagementBotsController>,
          Raw<ManagementBotsController>,
          Raw<ManagementBotsController>
        >
    with $Provider<Raw<ManagementBotsController>> {
  /// The Bots of a Host, read again while something shows them. Without access
  /// there is nothing in it.
  ManagementBotsProvider._({
    required ManagementBotsFamily super.from,
    required String super.argument,
  }) : super(
         retry: null,
         name: r'managementBotsProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$managementBotsHash();

  @override
  String toString() {
    return r'managementBotsProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  $ProviderElement<Raw<ManagementBotsController>> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  Raw<ManagementBotsController> create(Ref ref) {
    final argument = this.argument as String;
    return managementBots(ref, argument);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(Raw<ManagementBotsController> value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<Raw<ManagementBotsController>>(
        value,
      ),
    );
  }

  @override
  bool operator ==(Object other) {
    return other is ManagementBotsProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$managementBotsHash() => r'5caa00a77e31eea82ad57f5ed5575c03c447146b';

/// The Bots of a Host, read again while something shows them. Without access
/// there is nothing in it.

final class ManagementBotsFamily extends $Family
    with $FunctionalFamilyOverride<Raw<ManagementBotsController>, String> {
  ManagementBotsFamily._()
    : super(
        retry: null,
        name: r'managementBotsProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// The Bots of a Host, read again while something shows them. Without access
  /// there is nothing in it.

  ManagementBotsProvider call(String runtimeId) =>
      ManagementBotsProvider._(argument: runtimeId, from: this);

  @override
  String toString() => r'managementBotsProvider';
}

/// The pinned chat tab of a Host. Leaving it only leaves the view: the
/// conversation, its Agent and the draft stay. A reload comes back to the chat,
/// but not to the files, which may be private.

@ProviderFor(OpenChats)
final openChatsProvider = OpenChatsFamily._();

/// The pinned chat tab of a Host. Leaving it only leaves the view: the
/// conversation, its Agent and the draft stay. A reload comes back to the chat,
/// but not to the files, which may be private.
final class OpenChatsProvider
    extends $NotifierProvider<OpenChats, OpenChatTabs> {
  /// The pinned chat tab of a Host. Leaving it only leaves the view: the
  /// conversation, its Agent and the draft stay. A reload comes back to the chat,
  /// but not to the files, which may be private.
  OpenChatsProvider._({
    required OpenChatsFamily super.from,
    required String super.argument,
  }) : super(
         retry: null,
         name: r'openChatsProvider',
         isAutoDispose: false,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$openChatsHash();

  @override
  String toString() {
    return r'openChatsProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  OpenChats create() => OpenChats();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(OpenChatTabs value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<OpenChatTabs>(value),
    );
  }

  @override
  bool operator ==(Object other) {
    return other is OpenChatsProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$openChatsHash() => r'9eb10464488e0b2ebe5259b1cb14ad3c6f48c30b';

/// The pinned chat tab of a Host. Leaving it only leaves the view: the
/// conversation, its Agent and the draft stay. A reload comes back to the chat,
/// but not to the files, which may be private.

final class OpenChatsFamily extends $Family
    with
        $ClassFamilyOverride<
          OpenChats,
          OpenChatTabs,
          OpenChatTabs,
          OpenChatTabs,
          String
        > {
  OpenChatsFamily._()
    : super(
        retry: null,
        name: r'openChatsProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: false,
      );

  /// The pinned chat tab of a Host. Leaving it only leaves the view: the
  /// conversation, its Agent and the draft stay. A reload comes back to the chat,
  /// but not to the files, which may be private.

  OpenChatsProvider call(String runtimeId) =>
      OpenChatsProvider._(argument: runtimeId, from: this);

  @override
  String toString() => r'openChatsProvider';
}

/// The pinned chat tab of a Host. Leaving it only leaves the view: the
/// conversation, its Agent and the draft stay. A reload comes back to the chat,
/// but not to the files, which may be private.

abstract class _$OpenChats extends $Notifier<OpenChatTabs> {
  late final _$args = ref.$arg as String;
  String get runtimeId => _$args;

  OpenChatTabs build(String runtimeId);
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref = this.ref as $Ref<OpenChatTabs, OpenChatTabs>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<OpenChatTabs, OpenChatTabs>,
              OpenChatTabs,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, () => build(_$args));
  }
}

/// The chat on screen, or null when another page or a file is.

@ProviderFor(shownChat)
final shownChatProvider = ShownChatFamily._();

/// The chat on screen, or null when another page or a file is.

final class ShownChatProvider
    extends $FunctionalProvider<String?, String?, String?>
    with $Provider<String?> {
  /// The chat on screen, or null when another page or a file is.
  ShownChatProvider._({
    required ShownChatFamily super.from,
    required String super.argument,
  }) : super(
         retry: null,
         name: r'shownChatProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$shownChatHash();

  @override
  String toString() {
    return r'shownChatProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  $ProviderElement<String?> $createElement($ProviderPointer pointer) =>
      $ProviderElement(pointer);

  @override
  String? create(Ref ref) {
    final argument = this.argument as String;
    return shownChat(ref, argument);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(String? value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<String?>(value),
    );
  }

  @override
  bool operator ==(Object other) {
    return other is ShownChatProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$shownChatHash() => r'664909894d28b74aa1e1db347a68c0a39877180e';

/// The chat on screen, or null when another page or a file is.

final class ShownChatFamily extends $Family
    with $FunctionalFamilyOverride<String?, String> {
  ShownChatFamily._()
    : super(
        retry: null,
        name: r'shownChatProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// The chat on screen, or null when another page or a file is.

  ShownChatProvider call(String runtimeId) =>
      ShownChatProvider._(argument: runtimeId, from: this);

  @override
  String toString() => r'shownChatProvider';
}
