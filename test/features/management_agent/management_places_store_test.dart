import 'dart:io';

import 'package:alera/src/features/management_agent/application/management_places_store.dart';
import 'package:alera_management/alera_management.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

void main() {
  test('places survive a restart and a damaged file is ignored', () async {
    final directory = await Directory.systemTemp.createTemp('alera-places');
    addTearDown(() => directory.delete(recursive: true));
    Future<ManagementPlaces> start() async {
      final places = ManagementPlaces()
        ..keepIn(ManagementPlacesFile(() async => directory));
      await places.ready;
      return places;
    }

    const place = (
      message: 'g:4',
      bottom: 30.5,
      last: 'g:9',
      length: 12,
      ended: true,
    );
    const page = (id: 'm1', bottom: 3.0);
    const dock = (id: 'm2', bottom: 4.0);
    final first = await start();
    first
      ..setChat('chat', place)
      ..setRoom('|', dock);
    ManagementPlaces.beside(first).setRoom('|', page);
    await first.save();

    final second = await start();
    expect(second.chat('chat'), place);
    expect(second.room('|'), dock);
    expect(ManagementPlaces.beside(second).room('|'), page);

    final file = File(p.join(directory.path, 'management-places-v1.json'));
    await file.writeAsString('{"rooms": 3');
    expect((await start()).chat('chat'), isNull);
  });
}
