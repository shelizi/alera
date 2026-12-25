// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'document_drafts.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// Unsaved edits. They outlive the editor, so that looking at a terminal or at
/// another workspace does not lose them.

@ProviderFor(DocumentDrafts)
final documentDraftsProvider = DocumentDraftsProvider._();

/// Unsaved edits. They outlive the editor, so that looking at a terminal or at
/// another workspace does not lose them.
final class DocumentDraftsProvider
    extends $NotifierProvider<DocumentDrafts, Map<DocumentKey, DocumentDraft>> {
  /// Unsaved edits. They outlive the editor, so that looking at a terminal or at
  /// another workspace does not lose them.
  DocumentDraftsProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'documentDraftsProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$documentDraftsHash();

  @$internal
  @override
  DocumentDrafts create() => DocumentDrafts();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(Map<DocumentKey, DocumentDraft> value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<Map<DocumentKey, DocumentDraft>>(
        value,
      ),
    );
  }
}

String _$documentDraftsHash() => r'0dad31d943d7828664f2b62df28dd6d0681a3b8e';

/// Unsaved edits. They outlive the editor, so that looking at a terminal or at
/// another workspace does not lose them.

abstract class _$DocumentDrafts
    extends $Notifier<Map<DocumentKey, DocumentDraft>> {
  Map<DocumentKey, DocumentDraft> build();
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref =
        this.ref
            as $Ref<
              Map<DocumentKey, DocumentDraft>,
              Map<DocumentKey, DocumentDraft>
            >;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<
                Map<DocumentKey, DocumentDraft>,
                Map<DocumentKey, DocumentDraft>
              >,
              Map<DocumentKey, DocumentDraft>,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, build);
  }
}
