/// An account of the private server as an administrator sees it: never what it
/// holds, only its name, dates, device names and how much it saved.
class const AdminAccount({
  required final String id,
  required final String email,
  required final DateTime? createdAt,
  required final DateTime? lastSignInAt,
  required final bool admin,
  required final bool current,
  required final List<String> deviceNames,
  required final int settingsRevisions,
  required final int botsRevisions,
}) {
  factory fromRuntime(Map<String, Object?> json) => AdminAccount(
    id: json['accountId']! as String,
    email: json['email']! as String,
    createdAt: DateTime.tryParse(json['createdAt'] as String? ?? ''),
    lastSignInAt: DateTime.tryParse(json['lastSignInAt'] as String? ?? ''),
    admin: json['admin'] == true,
    current: json['current'] == true,
    deviceNames: [
      for (final device in json['devices'] as List<Object?>? ?? const [])
        (device! as Map)['name'] as String? ?? '',
    ],
    settingsRevisions: json['settingsRevisions'] as int? ?? 0,
    botsRevisions: json['botsRevisions'] as int? ?? 0,
  );
}

class const AdminAccountReport({
  /// False for everybody who is no administrator.
  required final bool manages,
  required final bool passwordRequired,
  required final List<AdminAccount> accounts,
}) {
  factory fromRuntime(Map<String, Object?> json) => AdminAccountReport(
    manages: json['manages'] == true,
    passwordRequired: json['passwordRequired'] == true,
    accounts: [
      for (final item in json['accounts'] as List<Object?>? ?? const [])
        AdminAccount.fromRuntime((item! as Map).cast<String, Object?>()),
    ],
  );
}

/// The names the server gives these changes.
enum AdminAccountAction { grantAdmin, revokeAdmin, remove }
