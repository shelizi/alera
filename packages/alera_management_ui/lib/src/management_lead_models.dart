import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/foundation.dart';

import 'management_agent_options.dart';
import 'management_rooms_controller.dart';

enum ManagementLeadModelsState {
  loading,

  /// The Agent has reported, even if it offers no model.
  ready,

  failed,
}

/// What can be chosen for the Agent of the lead. It asks again while the Agent
/// starts, so it must only live as long as something shows it.
class ManagementLeadModels extends ChangeNotifier {
  ManagementLeadModels(this._rooms);
  final ManagementRoomsController _rooms;

  /// Tells answers for an earlier question apart.
  int _asked = 0;
  Timer? _again;
  bool _choosing = false;
  ManagementLeadModelsState _state = ManagementLeadModelsState.loading;
  List<ManagementAgentOption> _options = const [];

  List<ManagementAgentOption> get options => _options;
  bool get choosing => _choosing;

  /// Why there is no model to choose.
  String get problem => switch (_state) {
    ManagementLeadModelsState.loading => 'Loading models…',
    ManagementLeadModelsState.ready => 'Model: no options reported',
    ManagementLeadModelsState.failed =>
      'The models could not be loaded. Try again.',
  };

  Future<void> show() async {
    final asked = _ask();
    _options = const [];
    _state = ManagementLeadModelsState.loading;
    notifyListeners();
    await _read(asked, load: true);
  }

  /// Another app chose something else. What is known stays until then.
  Future<void> refresh() async {
    if (!_choosing) await _read(_ask());
  }

  Future<void> choose(ManagementAgentOption option, String value) async {
    if (_choosing) return;
    final asked = _ask();
    _choosing = true;
    notifyListeners();
    final answer = await _rooms.setLeadOption(option.id, value);
    _choosing = false;
    if (asked != _asked) return;
    if (answer != null) return _take(asked, answer);
    notifyListeners();
    await _read(asked);
  }

  int _ask() {
    _again?.cancel();
    return ++_asked;
  }

  Future<void> _read(int asked, {bool load = false}) async {
    Future<ManagementRoomLeadOptions> read({bool load = false}) =>
        _rooms.client.roomLeadOptions(load: load);
    try {
      var answer = await read();
      if (asked != _asked) return;
      if (load &&
          answer.current &&
          !answer.loading &&
          answer.configOptions.isEmpty) {
        answer = await read(load: true);
        if (asked != _asked) return;
      }
      _take(asked, answer);
    } catch (_) {
      if (asked != _asked) return;
      // Known choices stay, and choosing one tells what is wrong.
      if (_options.isEmpty) _state = ManagementLeadModelsState.failed;
      notifyListeners();
    }
  }

  void _take(int asked, ManagementRoomLeadOptions answer) {
    _options = ManagementAgentOption.listFrom(answer.configOptions);
    _state = _options.isNotEmpty
        ? ManagementLeadModelsState.ready
        : answer.loading
        ? ManagementLeadModelsState.loading
        : answer.phase == 'ready'
        ? ManagementLeadModelsState.ready
        : ManagementLeadModelsState.failed;
    notifyListeners();
    if (answer.loading || answer.changePending) {
      _again = Timer(const Duration(seconds: 1), () => unawaited(_read(asked)));
    }
  }

  @override
  void dispose() {
    _ask();
    super.dispose();
  }
}
