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
pub(super) fn remember(
    persistence: &SessionPersistence,
    provider: ManagementProvider,
    options: Vec<ManagementConfigOption>,
) {
    let folder = persistence.folder.clone();
    if options.is_empty() {
        return;
    }
    tokio::task::spawn_blocking(move || {
        if let Err(error) = write(&folder, provider, &options) {
            tracing::warn!("the choices an Agent offers were not saved: {error}");
        }
    });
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
