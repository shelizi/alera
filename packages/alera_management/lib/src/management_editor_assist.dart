/// How an editor assistant is asked for a change and how its answer is read and
/// placed. The rules are written down in `docs/chat-editor-context-20261231.md`
/// and its test data is shared with the GPUI app.
library;

/// For a conversation that gets editor context in the chat. This is an
/// agreement with the Agent, not a limit on what it may do.
String managementEditAsk(String editId, {String instructions = ''}) =>
    'If the user wants the file in the editor changed, answer with one fenced '
    'block of at least four backticks, longer than any line of backticks in '
    'it, tagged alera-edit:$editId, that holds the replacement for the '
    'selection, or the text to insert at the cursor when nothing is selected. '
    'The editor shows it as a difference and writes it only when the user '
    'accepts, so do not edit that file yourself. Questions, other files and '
    'other work are handled as usual.'
    '${instructions.isEmpty ? '' : '\n$instructions'}';

/// For the prompt box of the editor, whose Agent has no tool that could do
/// more. The tag finds the request again in the history.
String managementEditorAssistAsk(String editId, {String instructions = ''}) =>
    'Editor assistant, request alera-edit:$editId. Change the file named here '
    'with alera.propose_edit. For other files or commands, tell the user to '
    'press Continue in Chat.'
    '${instructions.isEmpty ? '' : '\n$instructions'}';

final _fence = RegExp(r'^(`{3,})(.*)$');
final _editTag = RegExp(r'^alera-edit:([A-Za-z0-9-]+)[ \t]*$');

/// The last proposal in [reply], with what is said around it. An answer
/// without a well formed block is only an answer.
({String answer, String? proposal, String? editId}) managementEditReply(
  String reply,
) {
  final lines = reply.split('\n');
  var fence = 0;
  var opened = 0;
  var info = '';
  ({int first, int last, String id})? found;
  var size = 0;
  var endedEarly = false;
  for (final (index, raw) in lines.indexed) {
    final match = _fence.firstMatch(raw.trimRight());
    if (match == null) continue;
    final length = match[1]!.length;
    if (fence == 0) {
      (fence, opened, info) = (length, index, match[2]!);
      // Such a block after a change was probably its real closing fence.
      if (found != null && info.isEmpty && length >= size) endedEarly = true;
    } else if (length >= fence && match[2]!.isEmpty) {
      final tag = fence >= 4 ? _editTag.firstMatch(info) : null;
      if (tag != null) {
        found = (first: opened, last: index, id: tag[1]!);
        size = fence;
        endedEarly = false;
      }
      fence = 0;
    }
  }
  // A fence left over means that the content ended somewhere else than meant.
  if (found == null || fence != 0 || endedEarly) {
    return (answer: reply, proposal: null, editId: null);
  }
  return (
    answer: [
      ...lines.take(found.first),
      ...lines.skip(found.last + 1),
    ].join('\n').trim(),
    proposal: lines.sublist(found.first + 1, found.last).join('\n'),
    editId: found.id,
  );
}

/// What goes into [text] for a proposal that replaces [start] to [end].
String managementEditInsertion(
  String text,
  int start,
  int end,
  String proposal,
) {
  final newline = text.contains('\r\n') ? '\r\n' : '\n';
  final inserted = proposal.replaceAll('\r\n', '\n').replaceAll('\n', newline);
  if (proposal.isEmpty || inserted.endsWith('\n')) return inserted;
  final wholeLines = start < end
      ? text.substring(start, end).endsWith('\n')
      : (start == 0 || text[start - 1] == '\n') &&
            start < text.length &&
            text[start] != '\n' &&
            text[start] != '\r';
  return wholeLines ? '$inserted$newline' : inserted;
}

/// Under which key unsaved text counts as received by the group chat, or null
/// when it has to be sent again every time.
String? managementRoomSentKey(List<String> recipients, {bool starts = false}) =>
    starts || recipients.length != 1 ? null : 'room:${recipients.single}';
