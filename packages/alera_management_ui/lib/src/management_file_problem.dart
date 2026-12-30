/// What the Host says about a file it could not send, as `file_problem_message`
/// in its `remote_files.rs` words it. The name of the file is not translated.
const managementFileProblems = [
  '{name} is larger than 25 MB and cannot be sent.',
  '{name} is empty and cannot be sent.',
  '{name} looks like a secret file and was not sent.',
  '{name} no longer exists.',
  '{name} changed while it was being sent. Send it again.',
  'The other computer does not have enough storage space for {name}.',
  '{name} could not be verified after transfer.',
  '{name} is not a regular file that can be sent.',
  '{name} could not be read.',
  '{name} could not be sent.',
];

final _patterns = [
  for (final template in managementFileProblems)
    (
      template,
      RegExp('^${template.split('{name}').map(RegExp.escape).join('(.+)')}\$'),
    ),
];

/// The template that [text] was made from, and the name of its file.
(String, String)? managementFileProblem(String text) {
  for (final (template, pattern) in _patterns) {
    if (pattern.firstMatch(text) case final match?) {
      return (template, match[1]!);
    }
  }
  return null;
}
