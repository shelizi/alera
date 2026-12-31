import 'package:alera_mobile/src/core/json_payload_fields.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_context.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_terminal_line_history.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_terminal_portable_checkpoint.dart';
import 'package:alera_shared/terminal_tab_title.dart';

class const WorkspaceTabSummary({
  required final String id,
  required final String workspaceId,
  required final String kind,
  required final String title,
  required final Map<String, Object?> payload,
  final String? runtimeTitle,
  final String? updatedAtRevision,
}) {
  bool get isTerminal => kind == 'terminal';
  bool get isPinned => payload['pinned'] == true;
  MobileAgentContextOwner? get contextOwner {
    final conversation = payload.optionalString('agentTitleConversationId');
    final session = payload.optionalString('terminalSessionId');
    if (!isTerminal ||
        conversation == null ||
        session == null ||
        payload['automationOwned'] == true) {
      return null;
    }
    final owner = MobileAgentContextOwner(
      workspaceId: workspaceId,
      tabId: id,
      sessionId: session,
      conversationId: conversation,
    );
    return owner.valid ? owner : null;
  }

  bool get canPin =>
      isTerminal &&
      updatedAtRevision != null &&
      DateTime.tryParse(updatedAtRevision!) != null &&
      payload['terminalSessionId'] is String &&
      (payload['terminalSessionId'] as String).isNotEmpty &&
      (!payload.containsKey('pinned') || payload['pinned'] is bool);

  /// A present but null/wrongly typed transfer record is unresolved evidence,
  /// not a never-transferred Tab. Do not fall back to legacy PTY termination.
  bool get hasTransferEvidence =>
      payload.containsKey('lastTerminalTabTransfer') ||
      payload.containsKey('lastTerminalTabExit');

  bool get hasMalformedTransferEvidence {
    if (!hasTransferEvidence) return false;
    final transfer = payload['lastTerminalTabTransfer'];
    if (!isTerminal || transfer is! Map) return true;
    for (final key in <String>['id', 'from', 'to', 'ptyInstanceToken']) {
      final value = transfer[key];
      if (value is! String || value.trim().isEmpty) return true;
    }
    if (payload.containsKey('lastTerminalTabExit')) {
      final exit = payload['lastTerminalTabExit'];
      final sessionId = terminalSessionId;
      if (exit is! Map ||
          exit['transferMutationId'] != transfer['id'] ||
          exit['ptyInstanceToken'] != transfer['ptyInstanceToken'] ||
          exit['workspaceId'] != transfer['to'] ||
          exit['sessionId'] != sessionId ||
          exit['exitCode'] is! int) {
        return true;
      }
    }
    return false;
  }

  bool get hasManualTitle => payload['manualTitle'] == true;

  /// Whether the title came from Alera and not from the user or the program.
  bool get isNamedByAlera =>
      const {'generated', 'assigned'}.contains(payload['agentTitleSource']);

  /// Whether the user gave the tab a name, which no work changes.
  bool get isNamedByUser => isTerminal && hasManualTitle && !isNamedByAlera;

  String get displayTitle {
    if (hasManualTitle) {
      return title;
    }
    final automaticTitle = runtimeTitle?.trim() ?? '';
    final shown = automaticTitle.isEmpty || automaticTitle == 'Terminal'
        ? title
        : automaticTitle;
    return isTerminal ? shownTerminalTitle(shown) : shown;
  }

  /// The PTY session handle for terminal tabs; the runtime falls back to the
  /// tab id when the payload carries no explicit session id.
  String get terminalSessionId =>
      payload.optionalString('terminalSessionId') ?? id;

  /// Last transfer *observed by this view*, not a refreshed Host value.
  /// A stale Mobile close must not silently acquire a newer receipt.
  String? get observedTransferMutationId {
    final transfer = payload['lastTerminalTabTransfer'];
    if (transfer is! Map) return null;
    final id = transfer['id'];
    return id is String && id.isNotEmpty ? id : null;
  }

  factory fromJson(Map<String, Object?> json) {
    return WorkspaceTabSummary(
      id: json.requiredString('id'),
      workspaceId: json.requiredString('workspaceId'),
      kind: json.requiredString('kind'),
      title: json.requiredString('title'),
      payload: json.mapValue('payload'),
      runtimeTitle: json.optionalString('runtimeTitle'),
      updatedAtRevision: json.optionalString('updatedAt'),
    );
  }

  WorkspaceTabSummary copyWithRuntimeTitle(String value) {
    return WorkspaceTabSummary(
      id: id,
      workspaceId: workspaceId,
      kind: kind,
      title: title,
      payload: payload,
      runtimeTitle: value,
      updatedAtRevision: updatedAtRevision,
    );
  }
}

class const MobileTerminalAttachment({
  required final String sessionId,
  required final bool created,
  required final bool running,
  required final List<int> snapshot,
  this.snapshotCols,
  final int? snapshotRows,
  final MobileTerminalLineHistory? lineHistory,
  final MobileTerminalPortableHistory? portableHistory,
}) {
  /// The size [snapshot] was written at, absent on a host that predates the
  /// field. Replaying the bytes at any other width lands every absolute cursor
  /// move and hard wrap in the wrong column, so a narrower client replays here
  /// and then resizes, letting its emulator reflow the wrapped lines.
  final int? snapshotCols;

  factory fromJson(Map<String, Object?> json) {
    return MobileTerminalAttachment(
      sessionId: json.requiredString('sessionId'),
      created: json['created'] == true,
      running: json['running'] == true,
      snapshot: json.base64Bytes('snapshotBase64'),
      snapshotCols: json.optionalPositiveInt('snapshotCols'),
      snapshotRows: json.optionalPositiveInt('snapshotRows'),
    );
  }
}

class const MobileTerminalSession({
  required final WorkspaceTabSummary tab,
  required final MobileTerminalAttachment attachment,
  final MobileTerminalAttachmentOutput? outputHandoff,
}) {
  factory fromJson(Map<String, Object?> json) {
    return MobileTerminalSession(
      tab: .fromJson(json.mapValue('tab')),
      attachment: .fromJson(json.mapValue('attachment')),
    );
  }
}
