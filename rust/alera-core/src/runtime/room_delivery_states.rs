//! How a message of the group chat gets from one state to another, as it is
//! today. A state that is not named under From is left as it is. "any" means
//! that the update itself asks for no state.
//!
//! "Where" names the function that changes `roomMessages.delivery`.
//!
//! # A new message
//!
//! | Event | From | To | Where |
//! | --- | --- | --- | --- |
//! | posted to somebody | new | queued | `post` |
//! | posted to nobody | new | none | `post` |
//! | it goes with the start of its worker | new | sending | `post_start` |
//! | it starts work on another computer | new | sending | `begin_remote_room_work_with_files` |
//!
//! # Sending
//!
//! | Event | From | To | Where |
//! | --- | --- | --- | --- |
//! | taken to be sent to a Bot | queued | sending | `send_room_message_to` |
//! | taken to be typed to a worker, also Send Now | queued | sending | `tell_room_worker`, `send_room_message_now` |
//! | a waiting task of another computer starts | any | sending | `promote_peer_pending_dispatch` |
//! | the courier takes it to another computer | queued, sending | sending | `begin_remote_message` |
//! | work on another computer is tried again | failed | sending | `retry_remote_room_work` |
//! | the Bot took it | sending | answering | `send_to_room_bot` |
//! | the Bot refused it | sending | queued | `send_to_room_bot` |
//! | the Terminal of the worker refused it before typing | sending | queued | `tell_room_worker`, `send_room_message_now`, `type_to_room_worker` |
//! | the write to the Terminal is confirmed | sending | delivered | `finish_room_worker_message` |
//! | the write failed and typed nothing | sending | queued | `finish_room_worker_message` |
//! | the write failed otherwise | sending | uncertain | `finish_room_worker_message` |
//! | the start with the message succeeded | sending | delivered | `room_worker_start.rs`, `settle_peer_start` |
//! | the start with the message failed | sending | failed | `room_worker_start.rs`, `settle_peer_start` |
//! | it is unknown whether the start worked | sending | uncertain | `room_worker_start.rs` |
//! | a start of another computer is stopped | sending | failed | `peer_startup.rs` |
//!
//! # The receiver is gone
//!
//! | Event | From | To | Where |
//! | --- | --- | --- | --- |
//! | the worker cannot be reached before sending | queued | failed | `tell_room_worker` |
//! | the worker cannot be typed to after sending began | sending | failed | `handle_room_worker_interrupted`, `type_to_room_worker` |
//! | the Terminal closed during the write | sending | uncertain | `handle_room_tick` |
//! | the Terminal or Agent of the work ended | queued | failed | `fail_unsent_assignment_messages` |
//! | the Terminal or Agent of the work ended | sending | uncertain | `fail_unsent_assignment_messages` |
//! | the Bot is removed | queued | failed | `forget_bot` |
//! | the Bot is removed | answering | interrupted | `forget_bot` |
//!
//! # The turn
//!
//! | Event | From | To | Where |
//! | --- | --- | --- | --- |
//! | the turn answered, or said something early | answering | answered | `settle_answered` |
//! | the turn did not finish | answering | interrupted | `settle_answered` |
//! | the Agent stopped and its history is complete | answering | interrupted | `watch_room_bot` |
//! | the turn was refused for quota | answering | queued | `requeue_lead_turn` |
//! | the report of the worker answers it | delivered | answered | `answer_delivered` |
//! | the Bot was asked to ignore it and says what became of it | any | answering | `wait_for_room_answer` |
//!
//! # The user or the Bot
//!
//! | Event | From | To | Where |
//! | --- | --- | --- | --- |
//! | taken back before it left | queued | cancelled | `change_room_message`, `recall_room_message`, `cancel_sent_message` |
//! | a refused message was asked to be ignored | queued | cancelled | `carry_room_recalls` |
//! | taken back from the way to another computer | queued, sending with files | cancelled | `give_up_remote_message` |
//! | Retry | failed | queued | `change_room_message` |
//! | Retry of a message for another computer | failed, uncertain | queued | `retry_remote_message` |
//! | the work is stopped | queued | cancelled | `stop_bot_work` |
//! | the work is stopped | sending, answering | interrupted | `stop_bot_work` |
//!
//! # The Host was replaced or ended
//!
//! | Event | From | To | Where |
//! | --- | --- | --- | --- |
//! | the Bot says the user stopped it | sending, answering | interrupted | `settle_heard_room_messages` |
//! | the Bot got it | sending | answering | `settle_heard_room_messages` |
//! | the Bot never got it | sending, answering | queued | `settle_heard_room_messages` |
//! | work for another computer never left | sending | failed | `settle_unsent` |
//! | any other message that was being sent here | sending | uncertain | `settle_interrupted_room_messages` |
//!
//! # Another computer does the work
//!
//! | Event | From | To | Where |
//! | --- | --- | --- | --- |
//! | it refused the message | queued, sending | failed | `refuse_remote_message` |
//! | it did nothing yet | sending | queued | `wait_remote_message` |
//! | the deadline passed | queued | failed | `expire_remote_messages` |
//! | the deadline passed | sending | uncertain | `expire_remote_messages` |
//! | the work ended | queued, sending | failed | `end_messages` |
//! | it says what became of the message | queued, sending, uncertain, failed | delivered, uncertain or failed | `take_in` |
//! | any event of the work | sending, uncertain, failed | delivered, or answered for a report | `post_remote_event` |
//! | a report of the work | delivered | answered | `post_remote_event` |
//! | contact was lost and it may have arrived | sending, uncertain | uncertain | `settle_remote_room_work` |
//! | it surely did not arrive | sending, uncertain | failed | `settle_remote_room_work` |
//!
//! # This computer does the work of another
//!
//! | Event | From | To | Where |
//! | --- | --- | --- | --- |
//! | the waiting message is refused, taken over or late | queued | failed | `fail` |
//! | the other computer sends it again, without files | failed, uncertain | queued | `send_again` |
//! | a waiting task is cancelled or fails | any | cancelled or failed | `end_peer_pending_dispatch` |
//!
//! # Requests to ignore a message (`roomRecalls.delivery`)
//!
//! | Event | From | To | Where |
//! | --- | --- | --- | --- |
//! | asked | new | queued | `ask_to_ignore` |
//! | taken to be sent | queued | sending | `recall_from_bot`, `recall_from_worker` |
//! | there is no one to tell | queued | failed | `refuse_room_errand` |
//! | the Bot took it or refused it | sending | delivered or queued | `recall_from_bot` |
//! | the worker took it, typed nothing, or it is unknown | sending | delivered, queued or uncertain | `finish_worker_recall` |
//! | the worker refused it | sending | queued or failed | `recall_from_worker` |
//! | the worker is gone during the write | sending | uncertain | `carry_room_recalls` |
//! | the Host ended during the write | sending | uncertain | `settle_interrupted_room_messages` |
