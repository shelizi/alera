import 'package:alera_management/alera_management.dart';
import 'package:flutter/foundation.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'mobile_management_memories.g.dart';

/// Unsent text, attachments and queued messages of each paired Host. They
/// outlive the pages of the Host, so going back does not discard them.
class MobileManagementMemories {
  /// Conversations shown in a sheet right now. The page of the Host below it
  /// shows the same ones, and gives way so that only one of them writes.
  final inSheets = ValueNotifier<Set<ManagementSessionMemory>>(const {});

  void enterSheet(ManagementSessionMemory memory) =>
      inSheets.value = {...inSheets.value, memory};

  void leaveSheet(ManagementSessionMemory memory) =>
      inSheets.value = {...inSheets.value}..remove(memory);

  final _hosts = <String, _HostMemory>{};

  /// The conversations of one pairing. Pairing the Host again starts empty.
  ({ManagementSessionMemory agent, ManagementSessionMemory bots}) of(
    String hostId,
    Object identity,
  ) {
    var known = _hosts[hostId];
    if (known == null || known.identity != identity) {
      known?.clear();
      known = _hosts[hostId] = _HostMemory(identity);
    }
    return (agent: known.agent, bots: known.bots);
  }

  void forget(String hostId) => _hosts.remove(hostId)?.clear();
}

class _HostMemory {
  _HostMemory(this.identity);

  final Object identity;

  /// The group chat is there until another conversation is chosen.
  final agent = ManagementSessionMemory()..selectedRoom = '';

  /// Separate from Management Agent, whose selection must not follow a Bot.
  final bots = ManagementSessionMemory();

  void clear() {
    agent.clear();
    bots.clear();
  }
}

@Riverpod(keepAlive: true)
MobileManagementMemories mobileManagementMemories(Ref ref) =>
    MobileManagementMemories();
