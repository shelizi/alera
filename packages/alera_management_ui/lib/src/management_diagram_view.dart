import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_svg/flutter_svg.dart';

import 'management_chat_platform.dart';
import 'management_diagrams.dart';
import 'management_file_access.dart';
import 'management_localizations.dart';

/// Pending and drawn blocks are this high, so nothing moves when one arrives.
const _height = 240.0;

/// The picture of a Mermaid block in place of its [code], which stays when
/// there is no picture.
class ManagementDiagramBody extends StatefulWidget {
  const ManagementDiagramBody({
    super.key,
    required this.store,
    required this.source,
    required this.code,
  });

  final ManagementDiagramStore store;
  final String source;
  final Widget code;

  @override
  State<ManagementDiagramBody> createState() => _ManagementDiagramBodyState();
}

class _ManagementDiagramBodyState extends State<ManagementDiagramBody> {
  ManagementDiagramResult? _result;
  Timer? _again;

  @override
  void initState() {
    super.initState();
    widget.store.addListener(_heard);
    _draw();
  }

  @override
  void didUpdateWidget(covariant ManagementDiagramBody old) {
    super.didUpdateWidget(old);
    if (old.store != widget.store) {
      old.store.removeListener(_heard);
      widget.store.addListener(_heard);
    }
    if (old.source != widget.source || old.store != widget.store) {
      _result = null;
      _draw();
    }
  }

  @override
  void dispose() {
    _again?.cancel();
    widget.store.removeListener(_heard);
    super.dispose();
  }

  void _heard() {
    if (_result case ManagementDiagramFailure(mayPass: true)) _draw();
  }

  /// Keeps what is shown until there is something new, so a try that runs does
  /// not move the chat.
  void _draw() {
    _again?.cancel();
    final source = widget.source;
    if (widget.store.known(source) case final known?) {
      setState(() => _result = known);
      return;
    }
    unawaited(
      widget.store.draw(source).then((result) {
        if (!mounted || widget.source != source) return;
        setState(() => _result = result);
        final wait = widget.store.dueIn(source);
        _again?.cancel();
        if (wait != null) _again = Timer(wait, _draw);
      }),
    );
  }

  @override
  Widget build(BuildContext context) {
    final muted = Theme.of(context).textTheme.labelSmall
        ?.copyWith(color: Theme.of(context).colorScheme.onSurfaceVariant);
    return SelectionContainer.disabled(
      child: switch (_result) {
        null => SizedBox(
          height: _height,
          child: Center(
            child: ManagementText('Drawing diagram...', style: muted),
          ),
        ),
        ManagementDiagram diagram => Tooltip(
          message: managementText(context, 'Open Diagram'),
          child: InkWell(
            onTap: () => unawaited(
              openManagementDiagram(context, diagram, widget.source),
            ),
            child: SizedBox(
              height: _height,
              width: double.infinity,
              child: Padding(
                padding: const EdgeInsets.all(8),
                child: SvgPicture.memory(
                  diagram.svg,
                  fit: BoxFit.scaleDown,
                  semanticsLabel: managementText(context, 'Diagram'),
                ),
              ),
            ),
          ),
        ),
        ManagementDiagramFailure failure => Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 10),
              child: ManagementText(failure.words, style: muted),
            ),
            widget.code,
          ],
        ),
      },
    );
  }
}

/// Shows a diagram large, in a tab where the app has tabs for files and in a
/// dialog elsewhere, as pictures are.
Future<void> openManagementDiagram(
  BuildContext context,
  ManagementDiagram diagram,
  String source,
) async {
  final platform = ManagementFileScope.of(context, listen: false)?.platform();
  final name = managementText(context, 'Diagram');
  final locale = managementLocale(context);
  if (platform?.showFile case final show?) {
    ManagementFileScope.shown(context);
    show(
      ManagementOpenFile(
        id: 'diagram-${source.hashCode}',
        name: name,
        view: ManagementLocaleScope(
          locale: locale,
          child: ManagementDiagramViewer(diagram: diagram, source: source),
        ),
      ),
    );
    return;
  }
  final narrow = MediaQuery.sizeOf(context).width < 600;
  await showDialog<void>(
    context: context,
    builder: (_) => ManagementLocaleScope(
      locale: locale,
      child: Dialog(
        insetPadding: EdgeInsets.all(narrow ? 12 : 32),
        clipBehavior: Clip.antiAlias,
        child: ManagementDiagramViewer(
          diagram: diagram,
          source: source,
          inDialog: true,
        ),
      ),
    ),
  );
}

/// A diagram with zoom and movement.
class ManagementDiagramViewer extends StatelessWidget {
  const ManagementDiagramViewer({
    super.key,
    required this.diagram,
    required this.source,
    this.inDialog = false,
  });

  final ManagementDiagram diagram;
  final String source;
  final bool inDialog;

  @override
  Widget build(BuildContext context) => Material(
    color: Theme.of(context).colorScheme.surface,
    child: Stack(
      fit: StackFit.expand,
      children: [
        InteractiveViewer(
          minScale: 0.5,
          maxScale: 12,
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: SvgPicture.memory(diagram.svg),
          ),
        ),
        Positioned(
          right: 8,
          top: 8,
          child: Row(
            children: [
              IconButton(
                tooltip: managementText(context, 'Copy source'),
                icon: const Icon(Icons.copy_outlined, size: 18),
                onPressed: () =>
                    unawaited(Clipboard.setData(ClipboardData(text: source))),
              ),
              if (inDialog)
                IconButton(
                  tooltip: managementText(context, 'Close'),
                  icon: const Icon(Icons.close, size: 18),
                  onPressed: () => Navigator.of(context).pop(),
                ),
            ],
          ),
        ),
      ],
    ),
  );
}
