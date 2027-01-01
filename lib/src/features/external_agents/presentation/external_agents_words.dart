import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:flutter/widgets.dart';

String externalTime(BuildContext context, DateTime? time) {
  if (time == null) return context.tr('Never');
  final local = time.toLocal();
  String two(int value) => value.toString().padLeft(2, '0');
  return '${local.year}-${two(local.month)}-${two(local.day)} '
      '${two(local.hour)}:${two(local.minute)}';
}

final RegExp _secretFiles = RegExp(
  r'^(.*): version control holds keys or credentials: (.*)$',
  dotAll: true,
);
final RegExp _errorPrefix = RegExp(r'^(Bad state|FormatException): ');
final RegExp _noRepository = RegExp(r'^(.*): not a readable git repository\.$');

/// The Host says why in English. The known reasons are translated.
String externalReason(BuildContext context, String failure) {
  // The client wraps a refusal of the Host in an error with its own prefix.
  final reason = failure.replaceFirst(_errorPrefix, '');
  if (_secretFiles.firstMatch(reason) case final match?) {
    return context.trTemplate(
      'Version control holds keys or credentials: {files}',
      <String, String>{'files': match.group(2)!},
    );
  }
  if (_noRepository.hasMatch(reason)) {
    return context.tr('This folder is not a readable git repository.');
  }
  return context.tr(reason);
}

/// A code of Slack, said in plain words.
String slackProblem(BuildContext context, String code) {
  final source = switch (code) {
    'invalid_auth' ||
    'not_authed' ||
    'token_revoked' ||
    'token_expired' ||
    'account_inactive' ||
    'missing_scope' ||
    'not_allowed_token_type' ||
    'no_permission' ||
    'access_denied' ||
    'org_login_required' ||
    'two_factor_setup_required' ||
    'team_access_not_granted' ||
    'ekm_access_denied' => 'Slack refused the token. Install the app again and paste the new token, or ask the workspace admin. ({code})',
    'channel_not_found' ||
    'not_in_channel' ||
    'is_archived' ||
    'posting_to_channel_denied' ||
    'restricted_action' ||
    'restricted_action_read_only_channel' ||
    'restricted_action_thread_only_channel' =>
      'Slack cannot post to this channel. Check the channel. ({code})',
    'message_limit_exceeded' =>
      'The message limit of the workspace is used up. ({code})',
    'invalid_token' ||
    'no_service' ||
    'no_active_hooks' ||
    'channel_is_archived' ||
    'action_prohibited' ||
    'no_team' ||
    'team_disabled' =>
      'Slack refused the webhook address. Check it or make a new one. ({code})',
    'unreachable' => 'Slack could not be reached. ({code})',
    'uncertain' => 'It is not known whether the message arrived. ({code})',
    _ => 'Slack refused the message. ({code})',
  };
  return context.trTemplate(source, <String, String>{'code': code});
}

/// A tool of an external Agent, as the audit names it.
String externalToolName(String tool) => switch (tool) {
  'work_list' => 'List Work',
  'work_claim' => 'Claim Work',
  'work_progress' => 'Report Progress',
  'work_ask' => 'Ask A Question',
  'work_report' => 'Report Result',
  'list_files' => 'List Files',
  'read_file' => 'Read File',
  'search_text' => 'Search Text',
  'apply_patch' => 'Change Files',
  'diff' => 'View Changes',
  'commit' => 'Commit',
  _ => tool,
};
