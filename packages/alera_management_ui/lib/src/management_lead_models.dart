import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/foundation.dart';

import 'management_agent_options.dart';
import 'management_rooms_controller.dart';

enum ManagementLeadModelsState {
  loading,

  /// The Agent has reported, even if it offers no model.
  ready,

  /// Another Agent, which reports once it is the lead.
  afterSaving,
  failed,
}

/// What can be chosen for one Agent of the lead. It asks again while the
/// Agent starts, so it must only live as long as something shows it.
class ManagementLeadModels extends ChangeNotifier {
  ManagementLeadModels(this._rooms);
  final ManagementRoomsController _rooms;

  /// Tells answers for an earlier question apart.
  int _asked = 0;
  String? _provider;
  Timer? _again;
  bool _answered = false;
  bool _choosing = false;
  ManagementLeadModelsState _state = ManagementLeadModelsState.loading;
  List<ManagementAgentOption> _options = const [];

  ManagementLeadModelsState get state => _state;
  List<ManagementAgentOption> get options => _options;
  ManagementAgentOption? get model =>
      _options.where((option) => option.isModel).firstOrNull;

  /// Whether the Host has ever answered. An older one never does.
  bool get answered => _answered;
  bool get choosing => _choosing;

  /// Why there is no model to choose.
  String get problem => switch (_state) {
    ManagementLeadModelsState.loading => 'Loading models…',
    ManagementLeadModelsState.ready => 'Model: no options reported',
    ManagementLeadModelsState.afterSaving =>
      'The models of this Agent load after you save.',
    ManagementLeadModelsState.failed =>
      'The models could not be loaded. Try again.',
  };

  /// Without [provider], for the Agent of the lead.
  Future<void> show([String? provider]) async {
    final asked = _ask();
    _provider = provider;
    _options = const [];
    _state = ManagementLeadModelsState.loading;
    notifyListeners();
    await _read(asked, load: true);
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
        _rooms.client.roomLeadOptions(provider: _provider, load: load);
    try {
      var answer = await read();
      if (asked != _asked) return;
      if (load &&
          answer.current &&
          !answer.loading &&
          answer.configOptions.isEmpty) {
        _answered = true;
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
    _answered = true;
    _options = ManagementAgentOption.listFrom(answer.configOptions);
    _state = _options.isNotEmpty
        ? ManagementLeadModelsState.ready
        : !answer.current
        ? ManagementLeadModelsState.afterSaving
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
