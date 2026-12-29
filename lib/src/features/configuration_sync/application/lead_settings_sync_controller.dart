import 'package:alera/src/features/configuration_sync/domain/lead_settings_review.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:logging/logging.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';
part 'lead_settings_sync_controller.g.dart';

typedef LeadSettingsRequest = Future<Object?> Function(
  String action,
  LeadSettingsJson operation,
);

/// Null when the Host is too old. The account was checked by the other half of
/// the page.
@riverpod
Future<LeadSettingsRequest?> leadSettingsRequest(
  Ref ref, {
  required String accountId,
  required String origin,
}) async {
  final client = ref.watch(runtimeHostClientProvider);
  final capabilities = ref.watch(runtimeHostCapabilityClientProvider);
  if (!await capabilities.supportsRuntimeCapability('leadSettingsSyncV1')) {
    return null;
  }
  return (action, operation) => client.runtimeRequest(
    'configuration.cloud.$action',
    {'accountId': accountId, 'expectedOrigin': origin, 'operation': operation},
  );
}

@riverpod
class LeadSettingsSyncController extends _$LeadSettingsSyncController {
  @override
  Future<LeadSettingsSyncState> build(LeadSettingsRequest request) async =>
      LeadSettingsSyncState.of(await _review());

  Future<LeadSettingsReview> _review({int? revision, String? draft}) async =>
      LeadSettingsReview.fromJson(
        await request('botsReview', {
          'revision': ?revision,
          'purposeDraft': ?draft,
        }),
      );

  /// [revision] is an older version to go back to.
  Future<void> refresh({int? revision}) => _run((state) async {
    final review = await _review(revision: revision);
    return LeadSettingsSyncState.of(review).copyWith(history: state.history);
  });

  /// Has the Host look at the edited instructions. The other choices stay.
  Future<void> check() => _run((state) async {
    final draft = state.purposeText;
    final review = await _review(
      revision: state.review.revision == state.review.headRevision
          ? null
          : state.review.revision,
      draft: draft,
    );
    final next = LeadSettingsSyncState.of(review, draft: draft);
    return next.copyWith(
      history: state.history,
      confirmed: state.confirmed,
      choices: {
        ...next.choices,
        for (final item in review.items)
          if (item.id != 'purpose') item.id: ?state.choices[item.id],
        // Whoever edits the text wants to keep it.
        if (review.items.any((item) => item.id == 'purpose'))
          'purpose': LeadSettingsSide.local,
      },
    );
  });

  Future<void> loadHistory() => _run((state) async {
    final reply = await request('botsHistory', const {});
    final rows = reply is Map ? reply['revisions'] : null;
    return state.copyWith(
      history: [
        if (rows is List)
          for (final row in rows)
            if (row case {
              'revision': final int revision,
              'deviceName': final String device,
            })
              (revision: revision, device: device),
      ],
    );
  });

  void choose(String id, LeadSettingsSide side) {
    final now = state.requireValue;
    state = AsyncData(
      now.copyWith(
        choices: {...now.choices, id: side},
        confirmed: {...now.confirmed}..remove(id),
      ),
    );
  }

  void confirm(String id, {required bool confirmed}) {
    final now = state.requireValue;
    final next = {...now.confirmed};
    confirmed ? next.add(id) : next.remove(id);
    state = AsyncData(now.copyWith(confirmed: next));
  }

  void edit(String draft) =>
      state = AsyncData(state.requireValue.copyWith(draft: draft));

  void share({required bool share}) =>
      state = AsyncData(state.requireValue.copyWith(sharePurpose: share));

  Future<void> apply({required bool upload}) => _run((state) async {
    final review = state.review;
    final done = await request('botsApply', {
      'reviewStamp': review.stamp,
      'revision': review.revision,
      'purposeDraft': ?state.draft,
      'choices': {
        for (final item in review.items) item.id: ?state.choices[item.id]?.name,
      },
      'sharePurpose': state.sharePurpose,
      'confirmed': [...state.confirmed],
      'upload': upload,
    });
    final outcome = switch (done) {
      {'uploaded': true} => LeadSettingsOutcome.uploaded,
      {'pending': true} => LeadSettingsOutcome.waiting,
      {'outdated': true} => LeadSettingsOutcome.outdated,
      _ => LeadSettingsOutcome.appliedOnly,
    };
    try {
      final review = await _review();
      return LeadSettingsSyncState.of(review).copyWith(outcome: outcome);
    } catch (error) {
      // What was applied stays, so the page has to say so.
      return state.copyWith(
        outcome: outcome,
        error: leadSettingsProblem(error),
      );
    }
  });

  Future<void> retry() => _run((_) async {
    await request('botsRetry', const {});
    return LeadSettingsSyncState.of(await _review())
        .copyWith(outcome: LeadSettingsOutcome.uploaded);
  });

  Future<void> _run(
    Future<LeadSettingsSyncState> Function(LeadSettingsSyncState) operation,
  ) async {
    final before = state.requireValue;
    if (before.busy) return;
    // Leaving the page must not cut an upload off.
    final alive = ref.keepAlive();
    state = AsyncData(before.copyWith(busy: true));
    try {
      final next = await operation(before);
      if (ref.mounted) state = AsyncData(next);
    } catch (error, stack) {
      Logger('LeadSettingsSync').warning('Request failed', error, stack);
      if (ref.mounted) {
        state = AsyncData(before.copyWith(error: leadSettingsProblem(error)));
      }
    } finally {
      alive.close();
    }
  }
}
