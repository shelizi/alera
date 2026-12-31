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
  const ManagementDiagramFailure(this.words);

  /// Why only the source is shown.
  final String words;
}

const _tooLarge = ManagementDiagramFailure(
  'This diagram is too large to draw.',
);
const _refused = ManagementDiagramFailure('This diagram could not be drawn.');

/// The Host cannot be reached or is too old. It is asked again later.
const _unavailable = ManagementDiagramFailure(
  'The computer cannot draw diagrams right now.',
);

/// The pictures the Host drew. They stay while the app runs, so a chat that was
/// seen keeps them without the Host.
class ManagementDiagramStore {
  ManagementDiagramStore(this._request);

  final Future<ManagementJson> Function(String source) _request;

  static final _known = LinkedHashMap<String, ManagementDiagramResult>();
  static const _most = 64;
  final _asked = <String, Future<ManagementDiagramResult>>{};

  static void forget() => _known.clear();

  ManagementDiagramResult? known(String source) => _known[source];

  Future<ManagementDiagramResult> draw(String source) {
    if (_known[source] case final result?) return Future.value(result);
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
      return _keep(
        source,
        answer['reason'] == 'tooLarge' ? _tooLarge : _refused,
      );
    } catch (_) {
      return _unavailable;
    }
  }

  ManagementDiagramResult _keep(String source, ManagementDiagramResult result) {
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
