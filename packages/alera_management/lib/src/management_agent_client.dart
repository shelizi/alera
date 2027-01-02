import 'dart:convert';
import 'dart:typed_data';

import 'management_assignment.dart';
import 'management_bot.dart';
import 'management_external_work.dart';
import 'management_lead_todo.dart';
import 'management_session_cache.dart';

export 'management_session_cache.dart';

typedef ManagementRpc = Future<Object?> Function(
  String type,
  ManagementJson payload,
  Duration timeout,
);

/// A refusal of a Host that names its reason by a code. The errors of every
/// app's connection implement it.
abstract interface class ManagementCodedFailure implements Exception {
  String get code;

  /// What the Host said.
  String get message;
}

/// The Host gave no answer: the request never left, or the link was lost or
/// changed under it. It says nothing about what the Host thinks of it, which
/// every app's connection tells apart from a refusal by throwing this.
class ManagementUnanswered extends StateError {
  ManagementUnanswered(super.message);
}

/// Thin, explicitly addressed RPC adapter. It never infers a management
/// target from a selected project, tab, other device or cached generation.
class ManagementAgentClient {
  const ManagementAgentClient(this._rpc) : _prefix = 'managementAgent';
  const ManagementAgentClient.mobile(this._rpc) : _prefix = 'mobile.management';
  final String _prefix;
  final ManagementRpc _rpc;

  /// Whether the answers may come through the relay.
  bool get isRemote => _prefix != 'managementAgent';

  Future<ManagementJson> request(
    String method, [
    ManagementJson payload = const {},
    Duration timeout = const Duration(seconds: 15),
  ]) async => managementJson(await _rpc('$_prefix.$method', payload, timeout));

  /// The sentence the user sends an external Agent by hand. Only for the
  /// desktop app on this computer.
  Future<String> dispatchExternalNow(String assignmentId) async {
    final reply = managementJson(
      await _rpc('external.dispatchNow', {
        'assignmentId': assignmentId,
      }, const Duration(seconds: 15)),
    );
    return reply['command'] as String;
  }

  /// The commands of an external Agent. Only for this computer.
  Future<List<ManagementExternalCommand>> externalCommands(
    String assignmentId,
  ) async => ManagementExternalCommand.listFromJson(
    await _rpc('external.commands', {
      'assignmentId': assignmentId,
    }, const Duration(seconds: 15)),
  );

  Future<void> stopExternalCommand(String commandId) => _rpc(
    'external.stopCommand',
    {'commandId': commandId},
    const Duration(seconds: 20),
  );

  Future<ManagementJson> mobileAccess() => request('access');
  Future<ManagementJson> attention() => request('attention');

  Future<ManagementJson> preferences() => request('preferences');
  Future<List<ManagementJson>> providers() async =>
      managementItems((await request('providers'))['items']);
  Future<ManagementJson> providerSnapshot() => request('providers');
  Future<ManagementJson> probeProvider(String provider, int revision) =>
      request('probeProvider', {
        'provider': provider,
        'expectedRevision': revision,
      });

  Future<ManagementJson> savePreferences(
    int revision,
    ManagementJson preferences,
  ) => request('setPreferences', {
    'expectedRevision': revision,
    'preferences': preferences,
  });

  Future<List<ManagementJson>> sessions({bool includeArchived = false}) async =>
      managementItems(
        (await request('sessions', {
          'includeArchived': includeArchived,
        }))['items'],
      );

  Future<ManagementJson> createSession({
    required String id,
    required String provider,
    required String title,
    required bool mcpEnabled,
  }) => request('createSession', {
    'managementSessionId': id,
    'provider': provider,
    'title': title,
    'mcpEnabled': mcpEnabled,
  });

  Future<ManagementJson> updateSession({
    required String id,
    required int revision,
    required String title,
    required bool pinned,
    required bool archived,
  }) => request('updateSession', {
    'managementSessionId': id,
    'expectedRevision': revision,
    'title': title,
    'pinned': pinned,
    'archived': archived,
  });

  /// The Host owns Bots, so every app and phone sees the same list.
  Future<ManagementBots> bots() async =>
      ManagementBots.fromJson(await request('bots'));

  Future<ManagementBots> saveBots(
    int revision,
    List<ManagementBot> bots,
  ) async => ManagementBots.fromJson(
    await request('saveBots', {
      'expectedRevision': revision,
      'bots': [for (final bot in bots) bot.toJson()],
    }),
  );

  /// Creates a chat reserved for the Bot, with its instructions in place.
  Future<ManagementJson> createBotSession({
    required String id,
    required String botId,
    String? provider,
    String? title,
  }) => request('createBotSession', {
    'botId': botId,
    'managementSessionId': id,
    if (provider != null) 'provider': provider,
    if (title != null) 'title': title,
  });

  Future<ManagementBots> saveBotSchedule(
    ManagementBotSchedule schedule, {
    bool? enabled,
  }) async => ManagementBots.fromJson(
    await request('saveBotSchedule', schedule.toRequest(enabled: enabled)),
  );
  Future<ManagementBots> deleteBotSchedule(String id) async =>
      ManagementBots.fromJson(await request('deleteBotSchedule', {'id': id}));
  Future<ManagementBots> runBotSchedule(String id) async =>
      ManagementBots.fromJson(await request('runBotSchedule', {'id': id}));

  Future<List<ManagementLeadTodo>> saveLeadTodo({
    String? botId,
    String? id,
    String? content,
    ManagementLeadTodoStatus? status,
    int? order,
    bool? keepOpenOnAcceptance,
  }) async {
    final result = await request('saveLeadTodo', {
      'botId': ?botId,
      'id': ?id,
      'content': ?content,
      if (status != null) 'status': status.wire,
      'order': ?order,
      'keepOpenOnAcceptance': ?keepOpenOnAcceptance,
    });
    return [
      for (final row in managementItems(result['items'] ?? const []))
        ?ManagementLeadTodo.fromJson(row),
    ];
  }

  Future<List<ManagementLeadTodo>> deleteLeadTodo(
    String id, {
    String? botId,
  }) async {
    final result = await request('deleteLeadTodo', {'botId': ?botId, 'id': id});
    return [
      for (final row in managementItems(result['items'] ?? const []))
        ?ManagementLeadTodo.fromJson(row),
    ];
  }

  /// Workers of a Bot. Only the desktop apps may ask for them.
  Future<ManagementBotWork> botWork(String bot) async =>
      ManagementBotWork.fromJson(await request('botWork', {'botId': bot}));
  Future<ManagementBotWork> setBotWorkPaused(
    String bot, {
    required bool paused,
  }) async => ManagementBotWork.fromJson(
    await request('setBotWorkPaused', {'botId': bot, 'paused': paused}),
  );

  /// Ends work of the user. A phone is told nothing about it, so the answer is
  /// not read.
  Future<void> acceptRoomWork(
    String id,
    String evidence, {
    bool confirmed = false,
  }) => request('acceptAssignment', {
    'assignmentId': id,
    'evidence': evidence,
    if (confirmed) 'confirmed': true,
  });

  /// Asks the Bot that is responsible for the work, or the lead, to check the
  /// report. Nothing is accepted by that.
  Future<void> askLeadToCheck(String id) =>
      request('askLeadToCheck', {'assignmentId': id});

  /// Interrupts the worker and leaves its Terminal open.
  Future<ManagementBotWork> stopAssignment(String id) async =>
      ManagementBotWork.fromJson(
        await request('stopAssignment', {'assignmentId': id}),
      );

  /// The same from the group chat, see [acceptRoomWork].
  Future<void> stopRoomWork(String id, {bool confirmed = false}) => request(
    'stopAssignment',
    {'assignmentId': id, if (confirmed) 'confirmed': true},
  );

  /// The next Agent starts fresh and reads the conversation so far.
  Future<ManagementJson> switchAgent({
    required String id,
    required int revision,
    required String provider,
  }) => request('switchAgent', {
    'managementSessionId': id,
    'expectedRevision': revision,
    'provider': provider,
  }, const Duration(seconds: 30));

  /// Makes [id] the editor assistant of [workspaceId] for a request about
  /// [file], or with [release] an ordinary conversation again.
  Future<ManagementJson> editorAssistant(
    String id, {
    String? workspaceId,
    String? file,
    String? model,
    bool release = false,
  }) => request('editorAssistant', {
    'managementSessionId': id,
    'workspaceId': ?workspaceId,
    'file': ?file,
    'model': ?model,
    if (release) 'release': true,
  });
  Future<ManagementJson> status(String id) =>
      request('sessionStatus', {'managementSessionId': id});
  Future<ManagementJson> start(String id) =>
      request('startSession', {'managementSessionId': id});
  Future<ManagementJson> flushHistory(String id) =>
      request('flushHistory', {'managementSessionId': id});

  Future<ManagementJson> actionReceipts(
    String id, {
    String? beforeActionId,
    String? actionId,
    int limit = 16,
  }) {
    if (beforeActionId != null && actionId != null) {
      throw ArgumentError('Choose one receipt archive direction');
    }
    return request('actionReceipts', {
      'managementSessionId': id,
      'limit': limit,
      if (beforeActionId != null) 'beforeActionId': beforeActionId,
      if (actionId != null) 'actionId': actionId,
    });
  }

  Future<ManagementJson> history(
    String id, {
    int? after,
    int? before,
    int limit = 64,
  }) {
    if (after != null && before != null) {
      throw ArgumentError('Choose one history direction');
    }
    return request('sessionHistory', {
      'managementSessionId': id,
      'limit': limit,
      if (after != null) 'afterSequence': after,
      if (before != null) 'beforeSequence': before,
    });
  }

  Future<ManagementJson> stop(ManagementScope scope) =>
      request('stop', scope.fields);
  Future<ManagementJson> events(ManagementScope scope, int after) =>
      request('events', {...scope.fields, 'afterCursor': after, 'limit': 64});
  Future<ManagementJson> prompt(
    ManagementScope scope,
    String text, [
    List<ManagementAttachment> attachments = const [],
    String? projectId,
  ]) => _prompt(scope, text, attachments, projectId: projectId);

  /// The same while the Agent works, which reads it when it wants to. Only
  /// where the status says `takesMore`.
  Future<ManagementJson> promptMeanwhile(
    ManagementScope scope,
    String text,
    List<ManagementAttachment> attachments, [
    String? projectId,
  ]) =>
      _prompt(scope, text, attachments, meanwhile: true, projectId: projectId);

  Future<ManagementJson> _prompt(
    ManagementScope scope,
    String text,
    List<ManagementAttachment> attachments, {
    bool meanwhile = false,
    String? projectId,
  }) => request('prompt', {
    ...scope.fields,
    'text': text,
    if (meanwhile) 'meanwhile': true,
    'projectId': ?projectId,
    if (attachments.isNotEmpty)
      'attachments': [for (final item in attachments) item.toRequest()],
  });

  /// Null when nothing was saved about the call.
  Future<ManagementToolDetail?> toolDetail(
    String id,
    String generation,
    String call,
  ) async => ManagementToolDetail.fromJson(
    (await request('toolDetail', {
      'managementSessionId': id,
      'generation': generation,
      'toolCallId': call,
    }))['detail'],
  );

  static const maxUpload = 10 * 1024 * 1024;

  /// In parts, because a relayed request may not be larger than 1 MB.
  Future<ManagementAttachment> upload(
    String id,
    String uploadId,
    ManagementAttachment file,
  ) async {
    final bytes = file.bytes!;
    const part = 256 * 1024;
    var saved = <String, Object?>{};
    for (var offset = 0; offset < bytes.length; offset += part) {
      final end = offset + part < bytes.length ? offset + part : bytes.length;
      saved = await request('uploadAttachment', {
        'managementSessionId': id,
        'uploadId': uploadId,
        'name': file.name,
        'offset': offset,
        'data': base64Encode(Uint8List.sublistView(bytes, offset, end)),
      });
    }
    return ManagementAttachment(
      name: saved['name'] as String? ?? file.name,
      id: uploadId,
      image: saved['image'] == true,
      bytes: bytes,
    );
  }

  /// What is in a file of a message, or null when it is larger than [limit].
  /// Files outside of the group chat belong to [sessionId].
  Future<Uint8List?> attachmentContent(
    ManagementAttachment item, {
    required String? sessionId,
    required int limit,
  }) async {
    final content = BytesBuilder(copy: false);
    while (true) {
      final json = await request('attachmentContent', {
        if (item.messageId case final message?)
          'messageId': message
        else
          'managementSessionId': sessionId,
        'ref': item.ref,
        'offset': content.length,
      }, const Duration(seconds: 30));
      if (json['size'] case final int size when size > limit) return null;
      final part = base64Decode(json['data'] as String? ?? '');
      content.add(part);
      if (json['next'] == null) return content.takeBytes();
      if (part.isEmpty || content.length > limit) return null;
    }
  }

  /// Takes back one message of the user and everything after it.
  Future<ManagementJson> rewind({
    required String id,
    required int revision,
    required ({String generation, int cursor}) place,
  }) => request('rewindSession', {
    'managementSessionId': id,
    'expectedRevision': revision,
    'generation': place.generation,
    'cursor': place.cursor,
  }, const Duration(seconds: 30));

  /// Continues a chat in a new one, with everything before [before] or all.
  Future<ManagementJson> fork({
    required String source,
    required String id,
    required String title,
    ({String generation, int cursor})? before,
  }) => request('forkBotSession', {
    'sourceSessionId': source,
    'managementSessionId': id,
    'title': title,
    if (before != null) ...{
      'generation': before.generation,
      'cursor': before.cursor,
    },
  }, const Duration(seconds: 30));
  Future<ManagementJson> setConfigOption(
    ManagementScope scope,
    String configId,
    String value,
  ) => request('setConfigOption', {
    ...scope.fields,
    'configId': configId,
    'value': value,
  });
  Future<ManagementJson> cancel(ManagementScope scope, String turn) =>
      request('cancel', {...scope.fields, 'turnId': turn});
  Future<ManagementJson> permission(
    ManagementScope scope,
    String turn,
    String key,
    String? option,
  ) => request('permission', {
    ...scope.fields,
    'turnId': turn,
    'permissionKey': key,
    'optionId': option,
  });
  Future<ManagementJson> decide(
    ManagementScope scope,
    String turn,
    String action,
    bool approved,
  ) => request('actionDecision', {
    ...scope.fields,
    'turnId': turn,
    'actionId': action,
    'approved': approved,
  }, const Duration(seconds: 180));
}
