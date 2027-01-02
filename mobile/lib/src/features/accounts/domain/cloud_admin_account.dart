/// What an administrator of a private server sees of an account: never what it
/// holds, only its name, dates, device names and how much it saved.
class const CloudAdminAccount({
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
  factory fromJson(Map<String, Object?> json) => CloudAdminAccount(
    id: json['accountId']! as String,
    email: json['email']! as String,
    createdAt: DateTime.tryParse(json['createdAt'] as String? ?? ''),
    lastSignInAt: DateTime.tryParse(json['lastSignInAt'] as String? ?? ''),
    admin: json['admin'] == true,
    current: json['current'] == true,
    deviceNames: [
      for (final device in json['devices'] as List<Object?>? ?? const [])
        (device! as Map<String, Object?>)['name'] as String? ?? '',
    ],
    settingsRevisions: json['settingsRevisions'] as int? ?? 0,
    botsRevisions: json['botsRevisions'] as int? ?? 0,
  );
}

class const CloudAdminAccounts({
  required final List<CloudAdminAccount> accounts,

  /// False for an administrator who signs in with a provider only.
  required final bool passwordRequired,
}) {
  factory fromJson(Map<String, Object?> json) => CloudAdminAccounts(
    accounts: [
      for (final item in json['accounts'] as List<Object?>? ?? const [])
        CloudAdminAccount.fromJson(item! as Map<String, Object?>),
    ],
    passwordRequired: json['passwordRequired'] == true,
  );
}

/// The names the server gives these changes.
enum CloudAdminAction { grantAdmin, revokeAdmin, remove }
