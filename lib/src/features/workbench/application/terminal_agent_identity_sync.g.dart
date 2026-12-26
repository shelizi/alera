// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'terminal_agent_identity_sync.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// Display identities by terminal session, separate from the live status that
/// steering and notifications trust.

@ProviderFor(TerminalAgentIdentities)
final terminalAgentIdentitiesProvider = TerminalAgentIdentitiesProvider._();

/// Display identities by terminal session, separate from the live status that
/// steering and notifications trust.
final class TerminalAgentIdentitiesProvider
    extends
        $NotifierProvider<
          TerminalAgentIdentities,
          Map<String, TerminalAgentIdentity>
        > {
  /// Display identities by terminal session, separate from the live status that
  /// steering and notifications trust.
  TerminalAgentIdentitiesProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'terminalAgentIdentitiesProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$terminalAgentIdentitiesHash();

  @$internal
  @override
  TerminalAgentIdentities create() => TerminalAgentIdentities();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(Map<String, TerminalAgentIdentity> value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<Map<String, TerminalAgentIdentity>>(
        value,
      ),
    );
  }
}

String _$terminalAgentIdentitiesHash() =>
    r'e47e705a4a5b54fdf68c2c37bd65109ec98574f7';

/// Display identities by terminal session, separate from the live status that
/// steering and notifications trust.

abstract class _$TerminalAgentIdentities
    extends $Notifier<Map<String, TerminalAgentIdentity>> {
  Map<String, TerminalAgentIdentity> build();
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref =
        this.ref
            as $Ref<
              Map<String, TerminalAgentIdentity>,
              Map<String, TerminalAgentIdentity>
            >;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<
                Map<String, TerminalAgentIdentity>,
                Map<String, TerminalAgentIdentity>
              >,
              Map<String, TerminalAgentIdentity>,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, build);
  }
}

/// Keeps [TerminalAgentIdentities] current while the sidebar is shown. Listing
/// makes the Host look at its processes, and a changed answer comes back as an
/// `agentPresenceChanged` without `changes`, so nothing here has to poll.

@ProviderFor(terminalAgentIdentitySync)
final terminalAgentIdentitySyncProvider = TerminalAgentIdentitySyncProvider._();

/// Keeps [TerminalAgentIdentities] current while the sidebar is shown. Listing
/// makes the Host look at its processes, and a changed answer comes back as an
/// `agentPresenceChanged` without `changes`, so nothing here has to poll.

final class TerminalAgentIdentitySyncProvider
    extends $FunctionalProvider<void, void, void>
    with $Provider<void> {
  /// Keeps [TerminalAgentIdentities] current while the sidebar is shown. Listing
  /// makes the Host look at its processes, and a changed answer comes back as an
  /// `agentPresenceChanged` without `changes`, so nothing here has to poll.
  TerminalAgentIdentitySyncProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'terminalAgentIdentitySyncProvider',
        isAutoDispose: true,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$terminalAgentIdentitySyncHash();

  @$internal
  @override
  $ProviderElement<void> $createElement($ProviderPointer pointer) =>
      $ProviderElement(pointer);

  @override
  void create(Ref ref) {
    return terminalAgentIdentitySync(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(void value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<void>(value),
    );
  }
}

String _$terminalAgentIdentitySyncHash() =>
    r'd56e19f4d6bbb5fa115b6be3e2d20cb616bdf5a8';
