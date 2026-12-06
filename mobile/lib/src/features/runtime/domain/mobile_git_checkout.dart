import 'package:alera_mobile/src/core/json_payload_fields.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_branch_management.dart';

const mobileWorkspaceGitCheckoutCapability = 'mobileWorkspaceGitCheckoutV1';

enum MobileGitCheckoutAction { detach, restore, save }

class MobileGitCheckoutState {
  MobileGitCheckoutState._(this.wire);
  final Map<String, Object?> wire;
  String get workspaceId => wire['workspaceId'] as String;
  String get registeredBranch => wire['registeredBranch'] as String;
  String get registeredOid => wire['registeredOid'] as String;
  String get headOid => wire['headOid'] as String;
  bool get detached => wire['detached'] == true;
  bool get clean => wire['clean'] == true;
  bool get retained => wire['retained'] == true;
  bool get branchAvailable => wire['branchAvailable'] == true;

  factory MobileGitCheckoutState.fromJson(Map<String, Object?> json) {
    for (final key in [
      'workspaceId',
      'projectId',
      'instanceId',
      'registeredBranch',
      'registeredOid',
      'headOid',
    ]) {
      if (json.requiredString(key).isEmpty) {
        throw const FormatException('Incomplete checkout identity.');
      }
    }
    for (final key in ['detached', 'clean', 'retained', 'branchAvailable']) {
      if (json[key] is! bool) {
        throw const FormatException('Incomplete checkout state.');
      }
    }
    if (!validMobileLocalBranchName(json['registeredBranch'] as String) ||
        !_oid(json['registeredOid']) ||
        !_oid(json['headOid']) ||
        (json['detached'] == false &&
            (json['registeredOid'] != json['headOid'] ||
                json['retained'] != true ||
                json['branchAvailable'] != true))) {
      throw const FormatException('Inconsistent checkout state.');
    }
    return MobileGitCheckoutState._(Map.unmodifiable(json));
  }

  static bool _oid(Object? raw) =>
      raw is String && RegExp(r'^[0-9a-f]{40}$').hasMatch(raw);

  Map<String, Object?> request(
    MobileGitCheckoutAction action,
    String oid, {
    String? newBranch,
  }) {
    if (!_oid(oid) ||
        !clean ||
        (action != MobileGitCheckoutAction.save && !retained) ||
        (action == MobileGitCheckoutAction.restore &&
            (!detached || !branchAvailable || oid != registeredOid)) ||
        (action == MobileGitCheckoutAction.save &&
            (!detached ||
                oid != headOid ||
                newBranch == null ||
                !validMobileLocalBranchName(newBranch) ||
                newBranch == registeredBranch)) ||
        (action != MobileGitCheckoutAction.save && newBranch != null)) {
      throw StateError('Checkout cannot be applied to the reviewed state.');
    }
    return {
      'workspaceId': workspaceId,
      'observed': wire,
      'action': action.name,
      'targetOid': oid,
      'confirmed': true,
      'newBranch': ?newBranch,
    };
  }

  MobileGitCheckoutState verifyReceipt(
    Map<String, Object?> json,
    MobileGitCheckoutAction action,
    String oid, {
    String? newBranch,
  }) {
    request(action, oid, newBranch: newBranch);
    final previous = asJsonMap(json['observed']);
    final next = MobileGitCheckoutState.fromJson(asJsonMap(json['state']));
    if (json['action'] != action.name ||
        previous.length != wire.length ||
        !wire.entries.every((entry) => previous[entry.key] == entry.value) ||
        ![
          'workspaceId',
          'projectId',
          'instanceId',
          'registeredBranch',
          'registeredOid',
        ].every((key) => next.wire[key] == wire[key]) ||
        next.headOid != oid ||
        !next.clean ||
        next.detached != (action != MobileGitCheckoutAction.restore) ||
        (action == MobileGitCheckoutAction.save &&
            (json['newBranch'] != newBranch || !next.retained))) {
      throw StateError('Checkout result was not confirmed by Host.');
    }
    return next;
  }
}
