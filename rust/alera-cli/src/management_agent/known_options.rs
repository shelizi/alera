//! What each Agent last offered to choose from. An Agent says so only while it
//! runs, but its model can be chosen before that.
use super::*;
use alera_core::management_acp::ManagementConfigOption;

const MAX_FILE_BYTES: u64 = 512 * 1024;

fn file(folder: &Path, provider: ManagementProvider) -> Option<PathBuf> {
    let name = json!(provider);
    Some(
        crate::management_bot_instructions::runtime_of(folder)?
            .join("management-agent-options")
            .join(format!("{}.json", name.as_str()?)),
    )
}

/// Empty when the Agent never ran.
pub(crate) fn read(folder: &Path, provider: ManagementProvider) -> Vec<ManagementConfigOption> {
    file(folder, provider)
        .filter(|path| std::fs::metadata(path).is_ok_and(|meta| meta.len() <= MAX_FILE_BYTES))
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .unwrap_or_default()
}

/// Losing this only means that the Agent has to be asked again.
///
/// Every chat shares it, so what one chat chose must not become what another
/// one seems to use. Only a chat that chose nothing tells the `defaults`.
pub(super) fn remember(
    persistence: &SessionPersistence,
    provider: ManagementProvider,
    mut options: Vec<ManagementConfigOption>,
    defaults: bool,
) {
    let folder = persistence.folder.clone();
    let choices = persistence.choices.clone();
    if options.is_empty() {
        return;
    }
    tokio::task::spawn_blocking(move || {
        if !defaults || choices.is_some_and(|path| !lifecycle::read_choices(&path).is_empty()) {
            keep_defaults(&mut options, &read(&folder, provider));
        }
        if let Err(error) = write(&folder, provider, &options) {
            tracing::warn!("the choices an Agent offers were not saved: {error}");
        }
    });
}

fn keep_defaults(options: &mut [ManagementConfigOption], known: &[ManagementConfigOption]) {
    for option in options {
        let Some(old) = known.iter().find(|old| old.id == option.id) else {
            continue;
        };
        if option
            .options
            .iter()
            .any(|choice| choice.value == old.current_value)
        {
            option.current_value.clone_from(&old.current_value);
        }
    }
}

pub(crate) fn write(
    folder: &Path,
    provider: ManagementProvider,
    options: &[ManagementConfigOption],
) -> std::io::Result<()> {
    if read(folder, provider) == options {
        return Ok(());
    }
    let path = file(folder, provider).ok_or(std::io::ErrorKind::NotFound)?;
    if let Some(parent) = path.parent() {
        alera_core::runtime::prepare_private_runtime_directory(parent)?;
    }
    let mut temporary = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(folder))?;
    std::io::Write::write_all(&mut temporary, &serde_json::to_vec(options)?)?;
    temporary.persist(path)?;
    Ok(())
}

/// What the next session of `provider` in this chat starts with.
pub(crate) fn of_chat(
    folder: &Path,
    session: &str,
    provider: ManagementProvider,
    current: bool,
) -> Vec<ManagementConfigOption> {
    let mut options = read(folder, provider);
    let choices = handoff::choices(folder, session, provider, current);
    for option in &mut options {
        let Some(value) = choices.get(&option.id) else {
            continue;
        };
        if option.options.iter().any(|choice| choice.value == *value) {
            option.current_value.clone_from(value);
        }
    }
    options
}

fn is_effort(option: &ManagementConfigOption) -> bool {
    option.category == "thought_level"
}

/// The IDs of the model and the effort. An Agent that never ran here is
/// expected to call them what most Agents do.
fn ids(options: &[ManagementConfigOption]) -> (String, String) {
    let id = |kind: fn(&ManagementConfigOption) -> bool, usual: &str| {
        let known = options.iter().find(|option| kind(option));
        known.map_or_else(|| usual.to_owned(), |option| option.id.clone())
    };
    (id(is_model, "model"), id(is_effort, "effort"))
}

/// The model and the effort the user chose in this chat. None is the default
/// of the Agent.
pub(crate) fn explicit(
    folder: &Path,
    session: &str,
    provider: ManagementProvider,
) -> (Option<String>, Option<String>) {
    let (model, effort) = ids(&read(folder, provider));
    let mut chosen = handoff::choices(folder, session, provider, true);
    (chosen.remove(&model), chosen.remove(&effort))
}

/// Chooses them for a new chat, except a model the Agent does not offer.
pub(crate) fn prefer(
    folder: &Path,
    session: &str,
    provider: ManagementProvider,
    model: Option<String>,
    effort: Option<String>,
) -> std::io::Result<()> {
    let options = read(folder, provider);
    let offered = |value: &String| {
        let known = options.iter().find(|option| is_model(option));
        known.is_none_or(|option| option.options.iter().any(|choice| choice.value == *value))
    };
    let (model_id, effort_id) = ids(&options);
    if let Some(model) = model.filter(offered) {
        choose(folder, session, &model_id, &model)?;
    }
    if let Some(effort) = effort {
        choose(folder, session, &effort_id, &effort)?;
    }
    Ok(())
}

/// The models of every Agent that ever ran here, with their names.
pub(crate) fn models(folder: &Path) -> BTreeMap<String, BTreeMap<String, String>> {
    let of = |provider: ManagementProvider| {
        let options = read(folder, provider);
        let option = options.iter().find(|option| is_model(option))?;
        let models = option.options.iter();
        let models = models.map(|choice| (choice.value.clone(), choice.name.clone()));
        Some((json!(provider).as_str()?.to_owned(), models.collect()))
    };
    ManagementProvider::ALL.into_iter().filter_map(of).collect()
}

/// Remembers a choice for the next start of the Agent this chat has.
pub(crate) fn choose(folder: &Path, session: &str, id: &str, value: &str) -> std::io::Result<()> {
    let path = lifecycle::choice_file(folder, session).ok_or(std::io::ErrorKind::NotFound)?;
    lifecycle::save_choice(&path, id, value)
}

pub(crate) fn is_model(option: &ManagementConfigOption) -> bool {
    option.category == "model" || option.id == "model"
}

/// The name of the current choice of a kind, such as the model.
pub(crate) fn chosen_name(
    options: &[ManagementConfigOption],
    kind: impl Fn(&ManagementConfigOption) -> bool,
) -> Option<String> {
    let option = options.iter().find(|option| kind(option))?;
    let choice = option
        .options
        .iter()
        .find(|choice| choice.value == option.current_value)?;
    Some(choice.name.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_one_chat_chose_is_not_the_default_of_another() {
        let options = |current: &str, values: &[&str]| -> Vec<ManagementConfigOption> {
            let values: Vec<_> = values
                .iter()
                .map(|value| json!({"value":value,"name":value}))
                .collect();
            serde_json::from_value(json!([{"id":"model","name":"Model","category":"model",
                "currentValue":current,"options":values}]))
            .unwrap()
        };
        let known = options("default", &["default", "small"]);
        let mut chosen = options("small", &["default", "small", "new"]);
        keep_defaults(&mut chosen, &known);
        assert_eq!(chosen, options("default", &["default", "small", "new"]));
        // A default that is gone is not kept.
        let mut other = options("new", &["small", "new"]);
        keep_defaults(&mut other, &known);
        assert_eq!(other[0].current_value, "new");
    }
}
