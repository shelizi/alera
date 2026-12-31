import 'package:alera_mobile/management_client.dart';
import 'package:flutter_test/flutter_test.dart';

Map<String, Object?> _access(String mode) => {
  'remoteDispatch': true,
  'remoteResults': true,
  'mode': mode,
  'enabled': mode != 'disabled',
  'canControl': mode == 'control' || mode == 'review',
  'canReview': mode == 'review',
};

void main() {
  test('each mode allows what it says and no more', () {
    bool allows(String mode, Set<String> methods) => methods.every(
      (method) => mobileManagementAllows(_access(mode), method),
    );
    bool refuses(String mode, Set<String> methods) =>
        !methods.any((method) => mobileManagementAllows(_access(mode), method));
    expect(refuses('disabled', mobileManagementReads), isTrue);
    expect(allows('readOnly', mobileManagementReads), isTrue);
    expect(refuses('readOnly', mobileManagementControls), isTrue);
    expect(allows('control', mobileManagementControls), isTrue);
    expect(refuses('control', mobileManagementReviews), isTrue);
    expect(allows('review', mobileManagementReviews), isTrue);
    expect(mobileManagementAllows(_access('review'), 'unknown'), isFalse);
    // Agents are closed, reopened and allowed something at the computer.
    expect(
      refuses('review', {
        'closeRoomWorker',
        'reopenRoomWorker',
        'answerWorkerApproval',
      }),
      isTrue,
    );
    expect(mobileManagementAllows(null, mobileManagementReads.first), isFalse);
  });

  test('another computer needs a Host that takes it and full control', () {
    for (final method in mobileRemoteDispatchRequests) {
      bool allows(String mode, Set<String> capabilities) =>
          mobileManagementAllows(
            mobileManagementAccessAt(_access(mode), capabilities),
            method,
          );
      expect(allows('control', {mobileRemoteDispatchCapability}), isTrue);
      expect(allows('readOnly', {mobileRemoteDispatchCapability}), isFalse);
      expect(allows('control', const {}), isFalse);
    }
  });

  test('files of another computer need a Host that sends them', () {
    for (final method in mobileRemoteResultRequests) {
      bool allows(String mode, Set<String> capabilities) =>
          mobileManagementAllows(
            mobileManagementAccessAt(_access(mode), capabilities),
            method,
          );
      expect(allows('control', {mobileRemoteResultsCapability}), isTrue);
      expect(allows('readOnly', {mobileRemoteResultsCapability}), isFalse);
      expect(allows('control', const {}), isFalse);
    }
  });

  test('diagrams are asked only of a Host that draws them', () {
    bool draws(Set<String> capabilities) =>
        mobileManagementAccessAt(
          _access('readOnly'),
          capabilities,
        )['diagrams'] ==
        true;
    expect(draws({mobileDiagramsCapability}), isTrue);
    expect(draws(const {}), isFalse);
  });

  test('an answer that contradicts itself is refused', () {
    expect(verifiedMobileManagementAccess(_access('control')), isNotEmpty);
    for (final wrong in [
      {..._access('readOnly'), 'canControl': true},
      {..._access('disabled'), 'enabled': true},
      {..._access('control'), 'canReview': true},
      {..._access('control'), 'mode': 'admin'},
    ]) {
      expect(
        () => verifiedMobileManagementAccess(wrong),
        throwsFormatException,
      );
    }
  });
}
