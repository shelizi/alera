import 'dart:io';

import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_gate.dart';
import 'package:flutter_test/flutter_test.dart';

/// Attachments, tool details, edits and branches once worked on the Host and
/// in every test, and still never left the phone.
void main() {
  test('the phone may ask for everything the Host offers to phones', () {
    final host = File(
      '../rust/alera-cli/src/terminal_host/server/management_mobile_requests.rs',
    ).readAsStringSync();
    final start = host.indexOf('fn mobile_fields(');
    final table = host.substring(
      start,
      host.indexOf('_ => return None', start),
    );
    final offered = {
      for (final arm in RegExp(
        r'^        ("[a-zA-Z]+"(?:\s*\|\s*"[a-zA-Z]+")*)\s*=>',
        multiLine: true,
      ).allMatches(table))
        for (final name in RegExp('"([a-zA-Z]+)"').allMatches(arm[1]!))
          name[1]!,
    };
    expect(offered, contains('prompt'));
    // The gate and the attention button ask for these themselves.
    expect(offered.difference({'access', 'attention'}), {
      ...mobileManagementReads,
      ...mobileManagementReviews,
      ...mobileManagementControls,
    });
  });
}
