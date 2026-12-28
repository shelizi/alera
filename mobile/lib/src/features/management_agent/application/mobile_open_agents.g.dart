// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'mobile_open_agents.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// The open Agents of a Host for the menus of their tabs. Null with an older
/// Host, and for a phone that may not add them to the group chat.

@ProviderFor(mobileOpenAgents)
final mobileOpenAgentsProvider = MobileOpenAgentsFamily._();

/// The open Agents of a Host for the menus of their tabs. Null with an older
/// Host, and for a phone that may not add them to the group chat.

final class MobileOpenAgentsProvider
    extends
        $FunctionalProvider<
          AsyncValue<ManagementRoomAgents?>,
          ManagementRoomAgents?,
          FutureOr<ManagementRoomAgents?>
        >
    with
        $FutureModifier<ManagementRoomAgents?>,
        $FutureProvider<ManagementRoomAgents?> {
  /// The open Agents of a Host for the menus of their tabs. Null with an older
  /// Host, and for a phone that may not add them to the group chat.
  MobileOpenAgentsProvider._({
    required MobileOpenAgentsFamily super.from,
    required String super.argument,
  }) : super(
         retry: null,
         name: r'mobileOpenAgentsProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$mobileOpenAgentsHash();

  @override
  String toString() {
    return r'mobileOpenAgentsProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  $FutureProviderElement<ManagementRoomAgents?> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<ManagementRoomAgents?> create(Ref ref) {
    final argument = this.argument as String;
    return mobileOpenAgents(ref, argument);
  }

  @override
  bool operator ==(Object other) {
    return other is MobileOpenAgentsProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$mobileOpenAgentsHash() => r'990cb4d21a09c9156627a762092a4a7863c94287';

/// The open Agents of a Host for the menus of their tabs. Null with an older
/// Host, and for a phone that may not add them to the group chat.

final class MobileOpenAgentsFamily extends $Family
    with $FunctionalFamilyOverride<FutureOr<ManagementRoomAgents?>, String> {
  MobileOpenAgentsFamily._()
    : super(
        retry: null,
        name: r'mobileOpenAgentsProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// The open Agents of a Host for the menus of their tabs. Null with an older
  /// Host, and for a phone that may not add them to the group chat.

  MobileOpenAgentsProvider call(String hostId) =>
      MobileOpenAgentsProvider._(argument: hostId, from: this);

  @override
  String toString() => r'mobileOpenAgentsProvider';
}
