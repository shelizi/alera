import 'package:alera_mobile/src/features/runtime/domain/host_reachability.dart';
import 'package:alera_management/alera_management.dart';

import 'dart:async';

import 'package:alera_mobile/management_client.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:flutter_test/flutter_test.dart';

/// The phone and the web client keep what is on screen by this answer.
void main() {
  test('what the connection throws without an answer is told apart', () {
    for (final error in <Object>[
      StateError('Mobile runtime client closed.'),
      StateError('The relay transport is not connected.'),
      const RuntimeConnectionLost(),
    ]) {
      expect(mobileManagementFailure(error), isA<ManagementUnanswered>());
    }
    final refused = StateError('The question is closed.');
    expect(mobileManagementFailure(refused), same(refused));
  });

  test('silence says nothing about access', () {
    for (final error in [
      TimeoutException('Mobile runtime request timed out.'),
      const RuntimeConnectionLost(),
      StateError('The runtime host is busy. Retry the request.'),
      StateError('Management preferences unavailable.'),
      StateError('Paired device unavailable.'),
      StateError('Too many pending runtime requests.'),
      StateError('Mobile runtime client closed.'),
      StateError('Mobile runtime client is disposed.'),
    ]) {
      expect(mobileManagementUnanswered(error), isTrue, reason: '$error');
    }
  });

  test('an answer that is no permission is a refusal', () {
    for (final error in [
      StateError('Mobile Management Agent access is not authorized.'),
      StateError('Authentication required.'),
      const FormatException('Invalid management access policy'),
      const RuntimeConnectionReplaced(),
    ]) {
      expect(mobileManagementUnanswered(error), isFalse, reason: '$error');
    }
  });
}
