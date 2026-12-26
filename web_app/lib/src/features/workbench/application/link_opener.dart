import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'link_opener.g.dart';

typedef LinkOpener = void Function(Uri link);

/// `main` supplies the browser's, which only compiles for the web.
@Riverpod(keepAlive: true)
LinkOpener linkOpener(Ref ref) =>
    throw UnimplementedError('Override linkOpenerProvider.');
