/// How an editor assistant is asked for a change and how its answer is read.
/// This is an agreement with the Agent, not a limit on what it may do.
String managementEditAsk(String editId) =>
    'If the user wants the file in the editor changed, answer with one fenced '
    'block tagged alera-edit:$editId that holds the replacement for the '
    'selection, or the text to insert at the cursor when nothing is selected. '
    'The editor shows it as a difference and writes it only when the user '
    'accepts, so do not edit that file yourself. Questions, other files and '
    'other work are handled as usual.';

/// The last proposal in [reply], with what is said around it. An answer
/// without a well formed block is only an answer.
({String answer, String? proposal, String? editId}) managementEditReply(
  String reply,
) {
  final matches = RegExp(
    r'^(`{3,})alera-edit:([A-Za-z0-9-]+)[ \t]*\n(?:([\s\S]*?)\n)??\1[ \t]*$',
    multiLine: true,
  ).allMatches(reply);
  if (matches.isEmpty) return (answer: reply, proposal: null, editId: null);
  final block = matches.last;
  return (
    answer: '${reply.substring(0, block.start)}${reply.substring(block.end)}'
        .trim(),
    proposal: block.group(3) ?? '',
    editId: block.group(2),
  );
}
