/// What a Host says about a model or a thinking level it does not take, as
/// `agent_models.rs` and `managed_agent_launch_choices.rs` word it. A longer
/// sentence comes before one that would take it in.
const managementModelProblems = [
  'The computer that does the work could not check whether its Agent has the model {model}. Look at its Terminal.',
  '{agent} does not offer the model {model}. It offers: {models}.',
  '{agent} does not offer the model {model}.',
  'The model {model} has no thinking levels to choose from.',
  'The model {model} does not take the thinking level {effort}. It takes: {efforts}.',
  '{agent} does not know this thinking level. It takes: {efforts}.',
  '{agent} cannot be started with a chosen model.',
  '{agent} cannot be started with a chosen thinking level.',
  'This is not the name of a model of {agent}.',
];

final _name = RegExp(r'\{([a-z]+)\}');

final _patterns = [
  for (final template in managementModelProblems)
    (
      template,
      [for (final match in _name.allMatches(template)) match[1]!],
      RegExp('^${template.split(_name).map(RegExp.escape).join('(.+?)')}\$'),
    ),
];

/// The template that [text] was made from, and what was put into it. The names
/// of models may hold a slash.
(String, Map<String, String>)? managementModelProblem(String text) {
  for (final (template, names, pattern) in _patterns) {
    if (pattern.firstMatch(text) case final match?) {
      return (
        template,
        {for (final (at, name) in names.indexed) name: match[at + 1]!},
      );
    }
  }
  return null;
}
