import 'package:alera_management/alera_management.dart';

/// What the other computers of the account offer, as they last said. Nobody is
/// asked before the user looks for a project.
class ManagementRemoteHosts {
  ManagementRemoteHosts(this._client, this._changed);
  final ManagementAgentClient Function() _client;
  final void Function() _changed;
  List<ManagementRemoteHost> _hosts = const [];
  bool _reading = false;

  /// What to do after the running look: nothing, read, or ask them as well.
  bool? _again;
  int _epoch = 0;

  List<ManagementRemoteHost> get hosts => _hosts;

  /// With [refresh] the computers are asked too. The Host does that only once
  /// in a while, so this may be called for every letter.
  Future<void> look({bool refresh = false}) async {
    if (_reading) {
      _again = refresh || (_again ?? false);
      return;
    }
    _reading = true;
    final epoch = _epoch;
    try {
      final found = await _client().remoteProjects(refresh: refresh);
      if (epoch == _epoch) {
        _hosts = [for (final host in found) _known(host)];
        _changed();
      }
    } catch (_) {
      // What was known stays, and the next look asks again.
    } finally {
      _reading = false;
    }
    if (_again case final refresh?) {
      _again = null;
      if (epoch == _epoch) await look(refresh: refresh);
    }
  }

  /// A computer that could not be reached stays so until it answers again.
  ManagementRemoteHost _known(ManagementRemoteHost host) {
    if (!host.looking || host.problem != null) return host;
    final before = of(host.runtimeId)?.problem;
    return before == null
        ? host
        : ManagementRemoteHost(
            runtimeId: host.runtimeId,
            name: host.name,
            looking: true,
            problem: before,
            supportsAttachments: host.supportsAttachments,
            supportsModelChoice: host.supportsModelChoice,
            projects: host.projects,
            moreProjects: host.moreProjects,
            profiles: host.profiles,
          );
  }

  /// Reads the answer of those that were asked.
  void follow() {
    if (_hosts.any((host) => host.looking)) look();
  }

  ManagementRemoteHost? of(String runtimeId) =>
      _hosts.where((host) => host.runtimeId == runtimeId).firstOrNull;

  /// The name of a project the group chat has no work of yet.
  ManagementRoom? room(String? id) {
    for (final host in _hosts) {
      for (final project in host.projects) {
        if (host.room(project.id) == id) {
          return managementRemoteRoom(id!, host.name, project.name);
        }
      }
    }
    return null;
  }

  void forget() {
    _epoch++;
    _hosts = const [];
    _again = null;
  }
}

/// The same name everywhere, so that nobody takes it for a project of this
/// computer.
String managementRemotePlace(String host, String project) =>
    [host, project].where((part) => part.isNotEmpty).join(' / ');

ManagementRoom managementRemoteRoom(String id, String host, String project) =>
    ManagementRoom(projectId: id, name: managementRemotePlace(host, project));

/// Whether [id] is a project of another computer.
bool managementIsRemoteProject(String? id) => id?.startsWith('peer:') ?? false;
