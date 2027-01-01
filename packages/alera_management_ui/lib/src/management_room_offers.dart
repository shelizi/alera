import 'package:alera_management/alera_management.dart';
import 'package:flutter/widgets.dart';

import 'management_remote_draft.dart';
import 'management_remote_hosts.dart';
import 'management_room_address.dart';
import 'management_room_draft.dart';
import 'management_rooms_controller.dart';
import 'management_suggestions.dart';

/// Someone to write to, or a project to write about. A new Agent has the ID of
/// its profile, and one that is not in the chat yet that of its tab.
class ManagementRoomOffer {
  const ManagementRoomOffer({
    required this.target,
    this.starts = false,
    this.project = false,
    this.join,
    this.remote,
    this.closed,
  });
  final ManagementRoomTarget target;
  final bool starts;
  final bool project;
  final ManagementRoomAgent? join;

  /// What it makes of a task for another computer.
  final ManagementRemoteDraft? remote;

  /// Why it cannot be chosen now.
  final String? closed;
}

/// Who and what a `@` or `#` being written can mean, and which of them is
/// selected.
class ManagementRoomOffers {
  List<ManagementRoomOffer> offered = const [];
  int selected = 0;

  /// Closed by the user, until the text changes.
  bool _dismissed = false;

  /// The other computers were asked for the name being written now.
  bool _asked = false;

  static ({String query, int start})? projectBeingWritten(
    ManagementRoomsController rooms,
    TextEditingValue draft,
  ) => managementHostProjectCompletion(draft, [
    for (final peer in rooms.peers) peer.name,
  ]);

  void dismiss() {
    _dismissed = true;
    offered = const [];
  }

  void reopen() => _dismissed = false;

  /// To the next one that can be chosen, unless there are only others.
  void move(int step) {
    for (var tries = 0; tries < offered.length; tries++) {
      selected = (selected + step) % offered.length;
      if (offered[selected].closed == null) break;
    }
  }

  /// [detail] is what stands below a name, which is searched too.
  /// [lookForAgents] is called when somebody is being named.
  void update(
    ManagementRoomsController rooms,
    ManagementRoomDraft draft,
    ManagementRoomAddress to, {
    required String Function(ManagementRoomOffer offer) detail,
    required VoidCallback lookForAgents,
  }) {
    final remote = to.remote;
    final place = draft.atTag ? null : managementCompletion(draft.value);
    final project = draft.atTag
        ? null
        : projectBeingWritten(rooms, draft.value);
    if (project == null) {
      _asked = false;
    } else if (!_asked && rooms.peers.isNotEmpty) {
      _asked = true;
      rooms.lookForRemoteProjects();
    }
    final before = offered.elementAtOrNull(selected)?.target.id;
    final toWorker = !to.starts && to.target?.bot == false;
    if (project != null && !_dismissed && !toWorker) {
      // A worker stays in the project of its work.
      final query = project.query.toLowerCase();
      offered = [
        for (final room in rooms.rooms)
          if (room.name.toLowerCase().contains(query))
            ManagementRoomOffer(
              target: (bot: false, id: room.projectId, name: room.name),
              project: true,
            ),
        ..._remoteProjects(rooms, project.query),
      ];
    } else if (!_dismissed &&
        place != null &&
        !place.command &&
        remote != null) {
      final query = place.query.toLowerCase();
      offered = [
        for (final agent
            in rooms.remoteHost(remote.runtimeId)?.profiles ??
                const <ManagementRemoteProfile>[])
          if (agent.name.toLowerCase().contains(query))
            ManagementRoomOffer(
              target: (bot: false, id: agent.id, name: agent.name),
              starts: true,
              remote: remote.choose(profileId: agent.id),
            ),
      ];
    } else if (_dismissed || place == null || place.command) {
      offered = const [];
    } else {
      lookForAgents();
      final query = place.query.toLowerCase();
      offered = [
        for (final offer in <ManagementRoomOffer>[
          for (final target in rooms.targets)
            ManagementRoomOffer(target: target),
          ..._joining(rooms, query),
          for (final agent in rooms.agents)
            ManagementRoomOffer(
              target: (bot: false, id: agent.id, name: agent.name),
              starts: true,
            ),
        ])
          if (offer.target.name.toLowerCase().contains(query) ||
              detail(offer).toLowerCase().contains(query))
            offer,
      ];
    }
    final kept = offered.indexWhere((offer) => offer.target.id == before);
    final open = offered.indexWhere((offer) => offer.closed == null);
    selected = kept >= 0 && offered[kept].closed == null
        ? kept
        : open < 0
        ? 0
        : open;
  }

  /// The projects of the other computers, each below its computer. One that
  /// cannot take work shows what it offered last, but not to be chosen.
  Iterable<ManagementRoomOffer> _remoteProjects(
    ManagementRoomsController rooms,
    String query,
  ) => [
    for (final host in rooms.remoteHosts) ...[
      if (host.projects.isEmpty &&
          managementMatchesRemote(query, host.name, ''))
        ManagementRoomOffer(
          target: (bot: false, id: host.room(''), name: host.name),
          project: true,
          closed:
              host.problem ??
              (host.looking
                  ? 'Checking...'
                  : 'It offers no project to this computer.'),
        ),
      for (final project in host.projects)
        if (managementMatchesRemote(query, host.name, project.name))
          ManagementRoomOffer(
            target: (
              bot: false,
              id: host.room(project.id),
              name: managementRemotePlace(host.name, project.name),
            ),
            project: true,
            remote: ManagementRemoteDraft.of(host, project),
            closed: host.problem,
          ),
      if (host.moreProjects)
        ManagementRoomOffer(
          target: (bot: false, id: host.room(''), name: host.name),
          project: true,
          closed:
              'It has more than 500 projects. The rest are not listed and cannot be chosen here.',
        ),
    ],
  ];

  /// Agents nobody added yet. The list stays short until a name is written.
  Iterable<ManagementRoomOffer> _joining(
    ManagementRoomsController rooms,
    String query,
  ) {
    if (!rooms.offers('followAgents')) return const [];
    final found = [
      for (final agent
          in rooms.openAgents.items ?? const <ManagementRoomAgent>[])
        if (agent.canJoin)
          ManagementRoomOffer(
            target: (bot: false, id: agent.tabId, name: agent.name),
            join: agent,
          ),
    ];
    return query.isEmpty ? found.take(3) : found;
  }
}
