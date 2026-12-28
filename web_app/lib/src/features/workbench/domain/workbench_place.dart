import 'package:alera_mobile/remote_client.dart';

/// What the workbench is showing. A deeper level is empty until it is chosen.
class const WorkbenchPlace({
  required final String runtimeId,
  final String? workspaceId,
  final String? tabId,

  /// Files opened beside the terminals, in tab order.
  final List<WorkbenchDocument> documents = const [],

  /// The open file used last. It covers the terminal while [showDocument].
  final WorkbenchDocument? document,
  final bool showDocument = false,
}) {
  factory fromJson(Map<String, Object?> json) => WorkbenchPlace(
    runtimeId: json['runtimeId']! as String,
    workspaceId: json['workspaceId'] as String?,
    tabId: json['tabId'] as String?,
    documents: [
      for (final document in json['documents'] as List<Object?>? ?? const [])
        .fromJson(document! as Map<String, Object?>),
    ],
    document: switch (json['document']) {
      final Map<String, Object?> document => .fromJson(document),
      _ => null,
    },
    showDocument: json['showDocument'] == true,
  );

  Map<String, Object?> toJson() => {
    'runtimeId': runtimeId,
    'workspaceId': ?workspaceId,
    'tabId': ?tabId,
    if (documents.isNotEmpty)
      'documents': [for (final document in documents) document.toJson()],
    'document': ?document?.toJson(),
    if (showDocument) 'showDocument': true,
  };
}

/// Something opened beside the terminals: the text of a file, its changes in
/// one area or in one commit, everything one commit or branch changed, or a list
/// of commits.
class const WorkbenchDocument({
  required final String path,
  final MobileGitDiffArea? area,
  final String? commit,

  /// What [commit] is compared with. Null for the first commit.
  final String? baseCommit,

  /// Where to start reading the text. Not part of which document this is.
  final int? line,

  /// Whether its tab stays when another file is opened. Not part of which
  /// document this is either.
  final bool kept = false,

  /// Whether this lists the commits that changed [path].
  final bool history = false,

  /// The two branches this compares. [baseCommit] is where they separated and
  /// [commit] is the newest one of [comparedHead].
  final String? comparedBase,
  final String? comparedHead,

  /// The number of the pull request whose changes these are.
  final int? review,
}) {
  /// The commits that changed the file at [path].
  const new historyOf(String path)
    : this(path: path, history: true, kept: true);

  /// The commits of the repository with their graph.
  static const commitGraph = WorkbenchDocument.historyOf('');

  /// All changes of one commit.
  const new changesOf(String commit, {required String? baseCommit})
    : this(path: '', commit: commit, baseCommit: baseCommit, kept: true);

  /// Everything the pull request [number] changes.
  const new changesOfReview(int number)
    : this(path: '', review: number, kept: true);

  /// All changes on the branch [head] since it separated from [base].
  const new comparison({
    required String base,
    required String head,
    required String commit,
    required String baseCommit,
  }) : this(
         path: '',
         commit: commit,
         baseCommit: baseCommit,
         comparedBase: base,
         comparedHead: head,
         kept: true,
       );

  factory fromJson(Map<String, Object?> json) => WorkbenchDocument(
    path: json['path']! as String,
    area: switch (json['area']) {
      final String name => MobileGitDiffArea.values.byName(name),
      _ => null,
    },
    commit: json['commit'] as String?,
    baseCommit: json['baseCommit'] as String?,
    kept: json['kept'] == true,
    history: json['history'] == true,
    comparedBase: json['comparedBase'] as String?,
    comparedHead: json['comparedHead'] as String?,
    review: json['review'] as int?,
  );

  Map<String, Object?> toJson() => {
    'path': path,
    'area': ?area?.name,
    'commit': ?commit,
    'baseCommit': ?baseCommit,
    if (kept) 'kept': true,
    if (history) 'history': true,
    'comparedBase': ?comparedBase,
    'comparedHead': ?comparedHead,
    'review': ?review,
  };

  bool get isFile =>
      area == null && commit == null && !history && review == null;
  bool get isCommitGraph => history && path.isEmpty;
  bool get isComparison => comparedBase != null;

  /// Whether this shows every file that [commit] changed.
  bool get isWholeCommit => commit != null && path.isEmpty;

  /// Whether this is about one file, so that another file can take its place.
  bool get isOneFile => path.isNotEmpty && !history;

  String get name => path.split('/').last;

  /// Tells this document from every other one, also after a reload. Two branches
  /// share one comparison, whatever their newest commits are.
  String get key => history
      ? ['history', path].join('\n')
      : review != null
      ? ['review', review, path].join('\n')
      : isComparison
      ? ['comparison', comparedBase, comparedHead].join('\n')
      : ['file', path, area?.name, commit, baseCommit].join('\n');

  @override
  bool operator ==(Object other) =>
      other is WorkbenchDocument && other.key == key;

  @override
  int get hashCode => key.hashCode;
}

/// Where the page keeps which file of a [document] is looked at.
String changedFileKey(
  String runtimeId,
  String workspaceId,
  WorkbenchDocument document,
) => 'changed/$runtimeId/$workspaceId/${document.key}';

/// Keeps the place across a page reload.
abstract interface class WorkbenchPlaceStore {
  String? read();

  /// Null removes the saved place.
  void write(String? place);
}
