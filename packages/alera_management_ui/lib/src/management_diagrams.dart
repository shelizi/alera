import 'dart:collection';
import 'dart:convert';
import 'dart:typed_data';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/widgets.dart';

/// The languages of a fenced block that holds a Mermaid diagram.
const managementDiagramLanguages = {'mermaid', 'mmd', 'merman'};

/// What one message may show as pictures. Later blocks stay text.
const managementDiagramsPerMessage = 8;

/// The Host refuses longer sources, so they are not sent.
const _sourceBytes = 16 * 1024;

/// What became of one diagram.
sealed class ManagementDiagramResult {
  const ManagementDiagramResult();
}

class ManagementDiagram extends ManagementDiagramResult {
  const ManagementDiagram(this.svg, this.width, this.height);
  final Uint8List svg;
  final double width;
  final double height;
}

class ManagementDiagramFailure extends ManagementDiagramResult {
  const ManagementDiagramFailure(this.words, {this.mayPass = false});

  /// Why only the source is shown.
  final String words;

  /// Whether the same source may still be drawn later.
  final bool mayPass;
}

const _tooLarge = ManagementDiagramFailure(
  'This diagram is too large to draw.',
);
const _refused = ManagementDiagramFailure('This diagram could not be drawn.');

/// The Host was busy or its child did not answer.
const _missed = ManagementDiagramFailure(
  'This diagram could not be drawn.',
  mayPass: true,
);

/// The Host cannot be reached or is too old.
const _unavailable = ManagementDiagramFailure(
  'The computer cannot draw diagrams right now.',
  mayPass: true,
);

/// Tries in a row before the long pause.
const _tries = 3;
const _retryAfter = Duration(seconds: 30);
const _rest = Duration(minutes: 10);

typedef _PutOff = ({
  int count,
  DateTime at,
  ManagementDiagramFailure failure,
});

/// The pictures the Host drew. They stay while the app runs, so a chat that was
/// seen keeps them without the Host. What may pass is asked again, but not at
/// once and only a few times in a row.
class ManagementDiagramStore extends ChangeNotifier {
  ManagementDiagramStore(
    this._request, {
    bool Function()? supported,
    DateTime Function()? now,
  }) : _supported = supported ?? _always,
       _now = now ?? DateTime.now;

  final Future<ManagementJson> Function(String source) _request;

  /// Whether the Host says it draws. Nothing is sent to one that does not.
  final bool Function() _supported;
  final DateTime Function() _now;

  static bool _always() => true;

  /// Pictures and refusals, which the same source gets again.
  static final _known = LinkedHashMap<String, ManagementDiagramResult>();
  static const _most = 64;
  final _asked = <String, Future<ManagementDiagramResult>>{};
  final _putOff = <String, _PutOff>{};

  static void forget() => _known.clear();

  ManagementDiagramResult? known(String source) => _known[source];

  /// How long until [source] is worth asking for again, or null when that is
  /// not soon.
  Duration? dueIn(String source) {
    final put = _putOff[source];
    if (put == null || put.count % _tries == 0) return null;
    final left = put.at.add(_retryAfter).difference(_now());
    return left.isNegative ? Duration.zero : left;
  }

  /// The Host is back, so what could not be drawn is asked for again.
  void retry() {
    _putOff.clear();
    notifyListeners();
  }

  Future<ManagementDiagramResult> draw(String source) {
    if (_known[source] case final result?) return Future.value(result);
    if (!_supported()) return Future.value(_unavailable);
    if (_putOff[source] case final put?) {
      final pause = put.count % _tries == 0 ? _rest : _retryAfter;
      if (_now().difference(put.at) < pause) return Future.value(put.failure);
    }
    return _asked[source] ??= _ask(source).whenComplete(() {
      _asked.remove(source);
    });
  }

  Future<ManagementDiagramResult> _ask(String source) async {
    if (utf8.encode(source).length > _sourceBytes) {
      return _keep(source, _tooLarge);
    }
    try {
      final answer = await _request(source);
      if (answer['svg'] case final String svg) {
        final width = (answer['width'] as num?)?.toDouble() ?? 0;
        final height = (answer['height'] as num?)?.toDouble() ?? 0;
        if (width > 0 && height > 0) {
          return _keep(
            source,
            ManagementDiagram(utf8.encode(svg), width, height),
          );
        }
      }
      return switch (answer['reason']) {
        'tooLarge' => _keep(source, _tooLarge),
        'invalid' => _keep(source, _refused),
        _ => _later(source, _missed),
      };
    } catch (_) {
      return _later(source, _unavailable);
    }
  }

  ManagementDiagramResult _later(
    String source,
    ManagementDiagramFailure failure,
  ) {
    final count = (_putOff[source]?.count ?? 0) + 1;
    _putOff[source] = (count: count, at: _now(), failure: failure);
    if (_putOff.length > _most) _putOff.remove(_putOff.keys.first);
    return failure;
  }

  ManagementDiagramResult _keep(String source, ManagementDiagramResult result) {
    _putOff.remove(source);
    _known[source] = result;
    if (_known.length > _most) _known.remove(_known.keys.first);
    return result;
  }
}

/// Lets the Mermaid blocks of [child] be shown as pictures. Without it they
/// stay text.
class ManagementDiagrams extends InheritedWidget {
  const ManagementDiagrams({
    super.key,
    required this.store,
    required super.child,
  });

  final ManagementDiagramStore store;

  static ManagementDiagramStore? of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<ManagementDiagrams>()?.store;

  /// Offers in a dialog what [from] offers, because a dialog is not below it.
  static Widget Function(Widget child) carriedFrom(BuildContext from) {
    final store = from
        .getInheritedWidgetOfExactType<ManagementDiagrams>()
        ?.store;
    return (child) =>
        store == null ? child : ManagementDiagrams(store: store, child: child);
  }

  @override
  bool updateShouldNotify(ManagementDiagrams old) => store != old.store;
}
