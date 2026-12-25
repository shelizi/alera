// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'workspace_git_actions.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// The message being written, kept while other workspaces are shown.

@ProviderFor(CommitMessage)
final commitMessageProvider = CommitMessageFamily._();

/// The message being written, kept while other workspaces are shown.
final class CommitMessageProvider
    extends $NotifierProvider<CommitMessage, String> {
  /// The message being written, kept while other workspaces are shown.
  CommitMessageProvider._({
    required CommitMessageFamily super.from,
    required (String, String) super.argument,
  }) : super(
         retry: null,
         name: r'commitMessageProvider',
         isAutoDispose: false,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$commitMessageHash();

  @override
  String toString() {
    return r'commitMessageProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  CommitMessage create() => CommitMessage();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(String value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<String>(value),
    );
  }

  @override
  bool operator ==(Object other) {
    return other is CommitMessageProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$commitMessageHash() => r'fc58be81684bf62ca70d7ed58270f2e23ee6fd15';

/// The message being written, kept while other workspaces are shown.

final class CommitMessageFamily extends $Family
    with
        $ClassFamilyOverride<
          CommitMessage,
          String,
          String,
          String,
          (String, String)
        > {
  CommitMessageFamily._()
    : super(
        retry: null,
        name: r'commitMessageProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: false,
      );

  /// The message being written, kept while other workspaces are shown.

  CommitMessageProvider call(String runtimeId, String workspaceId) =>
      CommitMessageProvider._(argument: (runtimeId, workspaceId), from: this);

  @override
  String toString() => r'commitMessageProvider';
}

/// The message being written, kept while other workspaces are shown.

abstract class _$CommitMessage extends $Notifier<String> {
  late final _$args = ref.$arg as (String, String);
  String get runtimeId => _$args.$1;
  String get workspaceId => _$args.$2;

  String build(String runtimeId, String workspaceId);
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref = this.ref as $Ref<String, String>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<String, String>,
              String,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, () => build(_$args.$1, _$args.$2));
  }
}
