// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'terminal_transfer.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// `main` supplies the browser's, which only compiles for the web.

@ProviderFor(terminalTransfer)
final terminalTransferProvider = TerminalTransferProvider._();

/// `main` supplies the browser's, which only compiles for the web.

final class TerminalTransferProvider
    extends
        $FunctionalProvider<
          TerminalTransfer,
          TerminalTransfer,
          TerminalTransfer
        >
    with $Provider<TerminalTransfer> {
  /// `main` supplies the browser's, which only compiles for the web.
  TerminalTransferProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'terminalTransferProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$terminalTransferHash();

  @$internal
  @override
  $ProviderElement<TerminalTransfer> $createElement($ProviderPointer pointer) =>
      $ProviderElement(pointer);

  @override
  TerminalTransfer create(Ref ref) {
    return terminalTransfer(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(TerminalTransfer value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<TerminalTransfer>(value),
    );
  }
}

String _$terminalTransferHash() => r'db0f6fa5bffd7d27629707ac0245bf85a84e8372';
