import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_mobile/src/features/management_agent/infra/mobile_management_places.dart';
import 'package:flutter/foundation.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'mobile_management_memories.g.dart';

/// Unsent text, attachments and queued messages of each paired Host. They
/// outlive the pages of the Host, so going back does not discard them.
class MobileManagementMemories {
  MobileManagementMemories({this.placesOf, this.waitingOf});

  /// Keeps the places in some chats over a restart. Null keeps them until then.
  final MobileManagementPlaces Function(String chats)? placesOf;

  /// Keeps the messages that wait for the Host over a restart of the app.
  final MobileManagementPlaces Function(String chats)? waitingOf;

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
      if (placesOf case final placesOf?) {
        known.agent.places.keepIn(placesOf('$hostId.agent'));
        known.bots.places.keepIn(placesOf('$hostId.bots'));
      }
      if (waitingOf case final waitingOf?) {
        known.agent.keepWaitingIn(
          waitingOf('$hostId.agent'),
          owner: '$identity',
        );
        known.bots.keepWaitingIn(waitingOf('$hostId.bots'), owner: '$identity');
      }
    }
    return (agent: known.agent, bots: known.bots);
  }

  void forget(String hostId) {
    final known = _hosts.remove(hostId);
    known?.clear();
    known?.agent.places.clear();
    known?.bots.places.clear();
    for (final kept in [placesOf, waitingOf].nonNulls) {
      for (final chats in ['$hostId.agent', '$hostId.bots']) {
        // Without them there is nothing to remove.
        unawaited(kept(chats).remove().catchError((Object _) {}));
      }
    }
  }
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
    MobileManagementMemories(
      placesOf: MobileManagementPlaces.new,
      waitingOf: MobileManagementPlaces.waiting,
    );
