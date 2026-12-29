import 'dart:async';

import 'package:alera/src/features/configuration_sync/application/lead_settings_sync_controller.dart';
import 'package:alera/src/features/configuration_sync/domain/lead_settings_review.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

LeadSettingsJson item(
  String id, {
  String change = 'both',
  String? suggested,
  bool confirm = false,
}) => {
  'id': id,
  'local': 'here',
  'shared': 'there',
  'change': change,
  'suggested': suggested,
  'confirm': confirm,
};

LeadSettingsJson review(
  List<LeadSettingsJson> items, {
  String text = 'here',
  List<LeadSettingsJson> findings = const [],
}) => {
  'supported': true,
  'reviewStamp': 'stamp',
  'headRevision': 2,
  'revision': 2,
  'deviceName': 'Laptop',
  'pending': false,
  'hasLead': true,
  'items': items,
  'purpose': {
    'text': text,
    'shared': true,
    'share': findings.isEmpty,
    'findings': findings,
  },
};

class Host {
  final calls = <(String, LeadSettingsJson)>[];
  final replies = <String, Object?>{};

  Future<Object?> call(String action, LeadSettingsJson operation) async {
    calls.add((action, operation));
    final reply = replies[action];
    if (reply is Exception || reply is Error) throw reply!;
    return reply is Future<Object?> ? await reply : reply;
  }
}

void main() {
  Future<(LeadSettingsSyncController, LeadSettingsSyncState Function())> open(
    Host host,
  ) async {
    final container = ProviderContainer();
    addTearDown(container.dispose);
    final provider = leadSettingsSyncControllerProvider(host.call);
    container.listen(provider, (_, _) {});
    await container.read(provider.future);
    return (
      container.read(provider.notifier),
      () => container.read(provider).requireValue,
    );
  }

  test('nothing is sent before every difference is decided', () async {
    final host = Host()
      ..replies['botsReview'] = review([
        item('name'),
        item('pinned', change: 'elsewhere', suggested: 'shared'),
        item('asksFirst', confirm: true),
      ])
      ..replies['botsApply'] = {
        'applied': true,
        'uploaded': true,
        'pending': false,
      };
    final (controller, state) = await open(host);
    expect(state().choices, {'pinned': LeadSettingsSide.shared});
    expect(state().canApply, isFalse);
    controller
      ..choose('name', LeadSettingsSide.local)
      ..choose('asksFirst', LeadSettingsSide.shared);
    expect(state().canApply, isFalse, reason: 'it was not confirmed');
    controller.confirm('asksFirst', confirmed: true);
    expect(state().canApply, isTrue);
    // Another choice needs another confirmation.
    controller
      ..choose('asksFirst', LeadSettingsSide.local)
      ..choose('asksFirst', LeadSettingsSide.shared);
    expect(state().canApply, isFalse);
    controller.confirm('asksFirst', confirmed: true);

    await controller.apply(upload: true);
    final (action, sent) = host.calls[1];
    expect(action, 'botsApply');
    expect(sent, {
      'reviewStamp': 'stamp',
      'revision': 2,
      'choices': {'name': 'local', 'pinned': 'shared', 'asksFirst': 'shared'},
      'sharePurpose': true,
      'confirmed': ['asksFirst'],
      'upload': true,
    });
    expect(state().outcome, LeadSettingsOutcome.uploaded);
  });

  test('an edited text is checked by the Host first', () async {
    final host = Host()
      ..replies['botsReview'] = review([item('purpose'), item('name')]);
    final (controller, state) = await open(host);
    controller
      ..choose('purpose', LeadSettingsSide.local)
      ..choose('name', LeadSettingsSide.shared)
      ..edit('token=abc');
    expect(state().needsCheck, isTrue);
    expect(state().canApply, isFalse);
    host.replies['botsReview'] = review(
      [item('purpose', suggested: 'local'), item('name')],
      text: 'token=abc',
      findings: [
        {'kind': 'secret', 'line': 1, 'excerpt': 'token=…'},
      ],
    );
    await controller.check();
    expect(host.calls.last.$2, {'purposeDraft': 'token=abc'});
    expect(state().needsCheck, isFalse);
    expect(state().sharePurpose, isFalse, reason: 'something was found');
    expect(state().choices['name'], LeadSettingsSide.shared);
    expect(state().canApply, isTrue);
  });

  test('the outcome says when the upload did not finish', () async {
    final host = Host()..replies['botsReview'] = review([]);
    final (controller, state) = await open(host);
    for (final (reply, outcome) in [
      ({'pending': true}, LeadSettingsOutcome.waiting),
      ({'pending': false, 'outdated': true}, LeadSettingsOutcome.outdated),
      ({'pending': false}, LeadSettingsOutcome.appliedOnly),
    ]) {
      host.replies['botsApply'] = {
        'applied': true,
        'uploaded': false,
        ...reply,
      };
      await controller.apply(upload: true);
      expect(state().outcome, outcome);
    }
    host.replies['botsRetry'] = {'pending': false};
    await controller.retry();
    expect(state().outcome, LeadSettingsOutcome.uploaded);
  });

  test('a refusal keeps the choices and one request runs at a time', () async {
    final host = Host()..replies['botsReview'] = review([item('name')]);
    final (controller, state) = await open(host);
    controller.choose('name', LeadSettingsSide.local);
    host.replies['botsApply'] = StateError('Review them again.');
    await controller.apply(upload: false);
    expect(state().error, 'Review them again.');
    expect(state().choices, {'name': LeadSettingsSide.local});

    final answer = Completer<Object?>();
    host.replies['botsHistory'] = answer.future;
    final count = host.calls.length;
    final first = controller.loadHistory();
    await controller.refresh();
    expect(host.calls, hasLength(count + 1));
    answer.complete({
      'revisions': [
        {'revision': 1, 'deviceName': 'Laptop'},
        'damaged',
      ],
    });
    await first;
    expect(state().history.single, (revision: 1, device: 'Laptop'));
  });

  test('a server without the endpoint is named', () async {
    final host = Host()..replies['botsReview'] = {'supported': false};
    final (_, state) = await open(host);
    expect(state().review.supported, isFalse);
    expect(state().canApply, isFalse);
  });
}
