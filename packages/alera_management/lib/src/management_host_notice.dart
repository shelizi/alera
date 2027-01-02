/// The sentences of the Host by their code, as its `host_notices.json` has them.
/// A Host may word one differently later: the code still finds the sentence
/// this app has in four languages.
const managementHostNotices = <String, String>{
  'the_state_of_this': 'The state of this work has changed, so there is no report to check right now.',
  'there_is_no_lead': 'There is no lead.',
  'this_work_began_before': 'This work began before this computer got a new key, so it cannot be followed or stopped from here. Open Alera on the other computer to see it.',
  'sign_in_to_alera': 'Sign in to Alera first.',
  'this_computer_is_not': 'This computer is not in the list.',
  'private_cloud_is_disabled':
      'Private cloud is disabled. Explicitly enable your own server first.',
  'this_agent_cannot_receive': 'This Agent cannot receive work from another computer as terminal input, so it was not started.',
  'its_files_are_still':
      'Its files are still on their way from the other computer.',
  'the_work_ended_before': 'The work ended before this was read.',
  'the_other_computer_gave':
      'The other computer gave this up before all of it arrived.',
  'someone_else_took_this':
      'Someone else took this work over before it was read.',
  'the_other_computer_may':
      'The other computer may not give this work out any more.',
  'this_work_did_not':
      'This work did not come from another computer that can hand it over.',
  'there_is_no_lead_who':
      'There is no lead who could take care of this. Set up a lead first.',
  'alera_could_not_read': 'Alera could not read the list of this Agent on that computer. Leave model and effort empty to use what its profile says.',
  'alera_on_the_other': 'Alera on the other computer cannot choose a model or thinking level yet. Update it there, or leave them empty.',
  'the_other_computer_did': 'The other computer did not approve this one yet.',
  'a_message_can_send':
      'A message can send at most 20 files to another computer.',
  'files_could_not_be': 'Files could not be prepared.',
  'update_alera_on_the': 'Update Alera on the other computer first.',
  'the_other_computer_could': 'The other computer could not drop the unfinished message, so later ones may wait there for up to 24 hours. Update Alera there.',
  'the_message_is_no': 'The message is no longer in that state.',
  'the_other_computer_is': 'The other computer is being asked about this work right now. Try again in a moment.',
  'the_work_changed_meanwhile': 'The work changed meanwhile. Look at it again.',
  'files_are_on_their':
      'Files are on their way to that computer. Try again in a moment.',
  'this_cannot_be_done': 'This cannot be done from here for this work. Update Alera on the other computer.',
  'this_work_has_ended': 'This work has ended. Give new work instead.',
  'someone_else_is_in': 'Someone else is in charge of this work now.',
  'the_other_computer_cannot':
      'The other computer cannot receive files yet. Update Alera there.',
  'only_work_that_was': 'Only work that was reported can be accepted.',
  'nobody_over_there_took': 'Nobody over there took this work over.',
  'alera_on_the_other_computer': 'Alera on the other computer cannot send files back yet. Update it there.',
  'sign_in_to_alera_to': 'Sign in to Alera to reach the other computer.',
  'this_computer_is_not_connected':
      'This computer is not connected to the other one any more.',
  'this_computer_is_not_connected_to': 'This computer is not connected to the other one any more. Connect to it again to follow this work.',
  'this_work_began_before_the': 'This work began before the other computer got a new key, so it cannot be followed or stopped from here. Open Alera there to see it.',
  'the_other_computer_got': 'The other computer got a new key after this was written. Send it as a new message.',
  'the_other_computer_does': 'The other computer does not support receiving files yet. Update Alera there.',
  'it_is_not_known':
      'It is not known yet what the other computer offers. Try again.',
  'message_not_found': 'Message not found.',
  'the_other_computer_did_not': 'The other computer did not confirm this work yet. Try again in a moment.',
  'this_worker_is_not': 'This worker is not active any more.',
  'computer_not_paired': 'Computer not paired.',
  'this_agent_is_no': 'This Agent is no longer open.',
  'this_work_was_given':
      'This work was given to the Agent in the group chat, so it stays there.',
  'attached_files': 'Attached files:',
  'a_message_to_a': 'A message to a worker can have 4096 bytes.',
  'attachments_could_not_be': 'Attachments could not be read.',
  'this_difference_is_no': 'This difference is no longer kept.',
  'this_conversation_is_already':
      'This conversation is already open in another tab.',
  'this_agent_cannot_be': 'This Agent cannot be opened again.',
  'the_worktree_does_not': 'The worktree does not exist any more.',
  'the_agent_is_still': 'The Agent is still starting. Try again in a moment.',
  'this_agent_has_already':
      'This Agent has already ended, so nothing was closed.',
  'this_agent_has_started': 'This Agent has started other work since it was asked about, so it was not closed.',
  'this_terminal_was_moved':
      'This Terminal was moved from another worktree. Close its tab instead.',
  'this_terminal_is_not': 'This Terminal is not running there.',
  'this_terminal_has_not':
      'This Terminal has not reported an Agent, so it is not closed.',
  'bot_not_found': 'Bot not found',
  'the_worktree_is_being': 'The worktree is being changed.',
  'the_terminal_of_the': 'The Terminal of the Agent did not open.',
  'the_bot_waits_for': 'The Bot waits for your answer in its chat.',
  'stopped_before_the_agent': 'Stopped before the Agent read it.',
  'a_command_runs_on':
      'A command runs on its own, so it is sent when the turn is done.',
  'waits_until_the_bot': 'Waits until the Bot has finished what it does now.',
  'waits_until_the_worker': 'Waits until the worker is free.',
  'waits_until_the_change': 'Waits until the change of the worktree is done.',
  'not_sent_yet_no': 'Not sent yet: no Agent has reported from this Terminal since Alera connected to it, so Alera cannot tell whether it takes a message. It is sent as soon as the Agent reports.',
  'not_sent_yet_the': 'Not sent yet: the Agent was interrupted, and its input may still hold text. The message is sent after the next turn in its Terminal.',
  'not_sent_yet_the_agent': 'Not sent yet: the Agent stopped on its own, and Alera cannot confirm that its input is empty. Check its Terminal.',
  'waits_until_another_message':
      'Waits until another message to this Agent is typed.',
  'not_sent_yet_this': 'Not sent yet: this Terminal is being moved to another worktree or device.',
  'waits_until_the_reopened':
      'Waits until the reopened Agent says that it is ready.',
  'not_sent_yet_a': 'Not sent yet: a phone uses this Terminal and has text there that was not sent. The message goes out when that text is sent or the phone leaves the Terminal.',
  'not_sent_yet_the_worker': 'Not sent yet: the worker shows a question or an approval in its Terminal. It is sent after you answered there.',
  'the_terminal_closed_while': 'The Terminal closed while it was sent.',
  'the_agent_stopped_before': 'The Agent stopped before it finished.',
  'the_worker_is_no': 'The worker is no longer there.',
  'wait_for_the_current':
      'Wait for the current response, or cancel it, before changing the model.',
  'the_agent_does_not': 'The Agent does not offer this choice.',
  'the_choice_could_not': 'The choice could not be saved.',
  'this_bot_preview_needs':
      'This Bot preview needs the confirmation control in a supported app.',
  'this_card_sends_words': 'This card sends words to an Agent. Use its send button in a current app.',
  'this_question_has_fixed': 'This question has fixed choices.',
  'question_not_found': 'Question not found',
  'bot_preview_not_found': 'Bot preview not found.',
  'the_selected_agent_is': 'The selected Agent is no longer valid.',
  'agent_availability_could_not': 'Agent availability could not be checked.',
  'the_selected_agent_is_no':
      'The selected Agent is no longer available on this computer.',
  'the_agents_model_is':
      'The Agent\'s model is no longer available. Nothing was created.',
  'the_agents_thinking_level': 'The Agent\'s thinking level is no longer available. Nothing was created.',
  'only_the_other_computer': 'Only the other computer can send this again.',
  'a_message_to_another':
      'A message to another computer cannot be taken back once it left.',
  'it_cannot_be_cancelled':
      'It cannot be cancelled, because the other computer may have it.',
  'only_bots_can_get': 'Only Bots can get a message together.',
  'workspace_not_found_in': 'Workspace not found in this project.',
  'a_message_can_go': 'A message can go to 10 Bots at most.',
  'a_note_is_for': 'A note is for nobody.',
  'this_bot_is_no': 'This Bot is no longer available.',
  'this_cannot_be_done_for':
      'This cannot be done for work on another computer.',
  'this_worker_has_finished':
      'This worker has finished. Ask a Bot to start a new one.',
  'only_your_own_message':
      'Only your own message to an Agent can be taken back.',
  'this_message_never_arrived':
      'This message never arrived, so there is nothing to take back.',
  'the_agent_has_finished':
      'The Agent has finished, so it cannot be asked any more.',
  'the_agent_was_already':
      'The Agent was already asked to ignore this message.',
  'the_question_is_no': 'The question is no longer open',
  'the_agent_still_shows': 'The Agent still shows this question in its Terminal. Answer it there or here.',
  'only_the_lead_can': 'Only the lead can withdraw what others asked.',
  'an_agent_shows_this': 'An Agent shows this question in its Terminal and waits for it, so it cannot be withdrawn. Only the user answers it.',
  'status_hooks_are_off':
      'Status Hooks are off for this Agent, so its reports do not appear here.',
  'profile_not_allowed': 'Profile not allowed.',
  'only_a_worker_can': 'Only a worker can be interrupted.',
  'only_an_agent_in': 'Only an Agent in a Terminal can be interrupted. The Bot gets the message by itself.',
  'the_message_cannot_be': 'The message cannot be sent now.',
  'the_worker_shows_a':
      'The worker shows a question or an approval in its Terminal.',
  'the_terminal_is_in': 'The Terminal is in use.',
  'another_message_is_on': 'Another message is on its way.',
  'file_too_large': '{name} is larger than 25 MB and cannot be sent.',
  'file_empty': '{name} is empty and cannot be sent.',
  'file_secret': '{name} looks like a secret file and was not sent.',
  'file_missing': '{name} no longer exists.',
  'file_changed': '{name} changed while it was being sent. Send it again.',
  'file_no_space':
      'The other computer does not have enough storage space for {name}.',
  'file_not_verified': '{name} could not be verified after transfer.',
  'file_not_regular': '{name} is not a regular file that can be sent.',
  'file_not_read': '{name} could not be read.',
  'file_not_sent': '{name} could not be sent.',
  'relay_changed':
      'The server was changed or turned off, so it is not known whether this arrived.',
};

/// What to show for a text of the Host that carries `notice`. [sent] is what
/// it wrote, for a code this app does not know.
String managementHostSentence(Object? notice, String sent) {
  if (notice is Map) {
    if (managementHostNotices[notice['code']] case final template?) {
      final params = notice['params'];
      var complete = true;
      final said = template.replaceAllMapped(RegExp(r'\{([a-zA-Z]+)\}'), (
        match,
      ) {
        final value = params is Map ? params[match[1]] : null;
        complete = complete && value != null;
        return '${value ?? match[0]}';
      });
      if (complete) return said;
    }
  }
  return sent;
}
