import 'dart:math';
import 'dart:isolate';

import 'configuration_document.dart';
import 'configuration_merge.dart';
import 'portable_settings.dart';
import 'configuration_history.dart';
import 'private_preferences.dart';

abstract interface class ConfigurationCloud {
  Future<ConfigurationRevision?> head();
  Future<List<JsonMap>> history();
  Future<ConfigurationRevision> revision(int revision);
  Future<ConfigurationRevision> publish(JsonMap operation);
}

class ConfigurationLocalSnapshot({
  required final ConfigurationDocument document,
  required final String fingerprint,
  final ConfigurationRevision? base,
  final JsonMap? pending,
});

abstract interface class ConfigurationLocalTarget {
  String get label;
  Set<String> get ownedBlocks;
  Future<ConfigurationLocalSnapshot> read();
  Future<void> apply({
    required ConfigurationDocument document,
    required String expectedFingerprint,
    required ConfigurationRevision? base,
    required JsonMap? pending,
  });
  Future<void> published(String operationId, ConfigurationRevision revision);
}

class ConfigurationReview(
  final ConfigurationLocalSnapshot local,
  final ConfigurationRevision? head,
  final ConfigurationRevision? source,
  final ConfigurationMerge merge, {
  final Object? privateScope,
});

class ConfigurationSyncService({
  required final ConfigurationCloud cloud,
  required final ConfigurationLocalTarget target,
  final void Function() Function()? retain,
  final bool preferencesOnly = false,
  final String? privateOrigin,
  final Set<String> additionalPrivatePreferencePaths = const {},
}) {
  final _privateScope = Object();

  void _requireReviewScope(ConfigurationReview review) {
    if (preferencesOnly && !identical(review.privateScope, _privateScope)) {
      throw StateError('The private server or account changed. Review again.');
    }
  }

  Future<ConfigurationReview> review({int? historicalRevision}) async {
    requirePrivatePreferencePaths(additionalPrivatePreferencePaths);
    if (!preferencesOnly && additionalPrivatePreferencePaths.isNotEmpty) {
      throw StateError(
        'Partial ownership is only supported for private preferences.',
      );
    }
    final head = await cloud.head();
    final source = historicalRevision == null
        ? head
        : await cloud.revision(historicalRevision);
    final local = await target.read();
    final remote = source?.document ?? ConfigurationDocument.empty();
    if (preferencesOnly) {
      requirePrivatePreferences(remote);
      if (head != null) requirePrivatePreferences(head.document);
    }
    final localDocument = preferencesOnly
        ? privatePreferences(local.document)
        : local.document;
    final baseDocument = local.base == null
        ? null
        : preferencesOnly
        ? privatePreferences(local.base!.document)
        : local.base!.document;
    // An old revision supplies only supported blocks. Preserve today's opaque data.
    final input =
        head != null &&
            preferencesOnly &&
            additionalPrivatePreferencePaths.isNotEmpty
        ? privatePreferences(
            applyPrivatePreferences(
              head.document,
              remote,
              target.ownedBlocks,
              additionalPaths: additionalPrivatePreferencePaths,
            ),
          )
        : head != null && historicalRevision != null && !preferencesOnly
        ? configurationForRestore(head.document, remote, target.ownedBlocks)
        : head == null
        ? remote
        : head.document.withBlocks({
            for (final block in target.ownedBlocks) block: remote.json[block],
          });
    final ownedBlocks = target.ownedBlocks;
    final merge = await _buildMerge(
      localDocument,
      input,
      baseDocument,
      ownedBlocks,
      additionalPrivatePreferencePaths,
    );
    return ConfigurationReview(
      local,
      head,
      source,
      merge,
      privateScope: preferencesOnly ? _privateScope : null,
    );
  }

  Future<void> apply(ConfigurationReview review, {required bool upload}) async {
    _requireReviewScope(review);
    final merge = review.merge;
    final ownedBlocks = target.ownedBlocks;
    final document = await _resolveMerge(merge, ownedBlocks, preferencesOnly);
    final current = await cloud.head();
    if (current?.revision != review.head?.revision ||
        (preferencesOnly &&
            current?.document.digest != review.head?.document.digest)) {
      throw StateError(
        'The shared configuration changed. Review the latest version.',
      );
    }
    if (upload &&
        preferencesOnly &&
        (privateOrigin == null || privateOrigin!.isEmpty)) {
      throw StateError(
        'Review preferences against an explicitly selected private server.',
      );
    }
    final operation = upload
        ? <String, Object?>{
            'operationId': _operationId(),
            if (preferencesOnly) '_privateOrigin': privateOrigin,
            'expectedRevision': current?.revision,
            'document': document.json,
            'deviceName': target.label,
            'summary':
                '${review.merge.differences.length} configuration differences',
          }
        : null;
    final localDocument = preferencesOnly
        ? applyPrivatePreferences(
            review.local.document,
            document,
            ownedBlocks,
            additionalPaths: additionalPrivatePreferencePaths,
          )
        : document;
    await target.apply(
      document: localDocument,
      expectedFingerprint: review.local.fingerprint,
      base: current,
      pending: operation,
    );
    if (operation != null) await _publish(operation);
  }

  Future<void> retryPending() async {
    final local = await target.read();
    if (local.pending == null) throw StateError('No pending upload.');
    await _publish(local.pending!);
  }

  Future<ConfigurationReview> recoverReview(
    ConfigurationReview previous,
  ) async {
    _requireReviewScope(previous);
    final local = await target.read();
    try {
      final head = await cloud.head();
      if (local.fingerprint != previous.local.fingerprint ||
          head?.revision != previous.head?.revision) {
        return await review(
          historicalRevision:
              previous.source?.revision != previous.head?.revision
              ? previous.source?.revision
              : null,
        );
      }
    } catch (_) {
      // A failed upload must remain retryable even while Cloud is unavailable.
    }
    // Never attach a new fingerprint to an old proposal: that would bypass CAS.
    return ConfigurationReview(
      ConfigurationLocalSnapshot(
        document: previous.local.document,
        fingerprint: previous.local.fingerprint,
        base: previous.local.base,
        pending: local.pending,
      ),
      previous.head,
      previous.source,
      previous.merge,
      privateScope: previous.privateScope,
    );
  }

  Future<void> _publish(JsonMap operation) async {
    var payload = operation;
    if (preferencesOnly) {
      if (privateOrigin == null ||
          operation['_privateOrigin'] != privateOrigin) {
        throw StateError(
          'Pending upload belongs to another server or an older format. Review again.',
        );
      }
      requirePrivatePreferences(
        ConfigurationDocument(jsonMap(operation['document'])),
      );
      payload = {...operation}..remove('_privateOrigin');
    }
    final revision = await cloud.publish(payload);
    if (preferencesOnly) requirePrivatePreferences(revision.document);
    await target.published(operation['operationId'] as String, revision);
  }
}

// Top-level helpers deliberately keep the isolate closure outside the service
// instance. Capturing the service also captures the live HTTP client, Runtime
// connection, callbacks and providers, none of which are isolate-sendable.
Future<ConfigurationMerge> _buildMerge(
  ConfigurationDocument local,
  ConfigurationDocument remote,
  ConfigurationDocument? base,
  Set<String> ownedBlocks,
  Set<String> additionalPaths,
) => Isolate.run(
  () => ConfigurationMerge(
    local: local,
    remote: remote,
    base: base,
    ownedBlocks: ownedBlocks,
    additionalPaths: additionalPaths,
  ),
);

Future<ConfigurationDocument> _resolveMerge(
  ConfigurationMerge merge,
  Set<String> ownedBlocks,
  bool preferencesOnly,
) => Isolate.run(() {
  final result = merge.resolve();
  if (preferencesOnly) return privatePreferences(result);
  final errors = validateConfiguration(result, ownedBlocks: ownedBlocks);
  if (errors.isNotEmpty) throw StateError(errors.join('\n'));
  return result;
});

String _operationId() {
  final random = Random.secure();
  final bytes = List<int>.generate(16, (_) => random.nextInt(256));
  bytes[6] = (bytes[6] & 15) | 64;
  bytes[8] = (bytes[8] & 63) | 128;
  final hex = bytes.map((b) => b.toRadixString(16).padLeft(2, '0')).join();
  return '${hex.substring(0, 8)}-${hex.substring(8, 12)}-${hex.substring(12, 16)}-${hex.substring(16, 20)}-${hex.substring(20)}';
}
