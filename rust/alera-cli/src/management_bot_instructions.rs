//! A Bot's name, purpose and memory reach its Agent as the instruction files
//! every supported adapter already reads from its working folder.
use alera_core::runtime::prepare_private_runtime_directory;
use std::{fs, io, path::Path};

const MAX_NAME: usize = 80;
const MAX_PURPOSE: usize = 2000;
const MEMORY_SEED: &str = "# Memory\n";

pub(crate) struct BotInstructions {
    pub bot_id: String,
    pub name: String,
    pub purpose: String,
}

impl BotInstructions {
    pub(crate) fn new(bot_id: &str, name: &str, purpose: &str) -> Option<Self> {
        let name = name.trim();
        let purpose = purpose.trim();
        let id_ok = uuid::Uuid::parse_str(bot_id).is_ok_and(|id| id.to_string() == bot_id);
        (id_ok
            && !name.is_empty()
            && !name.chars().any(char::is_control)
            && name.encode_utf16().count() <= MAX_NAME
            && purpose.encode_utf16().count() <= MAX_PURPOSE)
            .then(|| Self {
                bot_id: bot_id.to_owned(),
                name: name.to_owned(),
                purpose: purpose.to_owned(),
            })
    }

    fn render(&self, memory: &Path) -> String {
        let purpose = if self.purpose.is_empty() {
            "Not set yet. Ask the user what to work on first, then remember it."
        } else {
            &self.purpose
        };
        format!(
            "# {name}\n\nYou are {name}, a persistent assistant the user created in Alera. Reply in the user's language.\n\n## Purpose\n\n{purpose}\n\n## Memory\n\nYour memory is shared by all of your chats and lives in `{memory}`. Read it before you start. When you learn something that will matter in a later chat, such as a preference, a decision or where a project lives, add a short note there. Never store passwords, tokens or other secrets.\n\n## How To Work\n\nThis folder is only your workspace. When a task concerns a project, use the path the user gives you. When you need a decision, ask one clear question and wait.\n",
            name = self.name,
            memory = memory.display(),
        )
    }

    /// Existing memory is never overwritten.
    pub(crate) fn write(&self, runtime_dir: &Path, conversation: &Path) -> io::Result<()> {
        let bots = runtime_dir.join("bots");
        let home = bots.join(&self.bot_id);
        for directory in [bots.as_path(), home.as_path(), conversation] {
            prepare_private_runtime_directory(directory)?;
        }
        let memory = home.join("MEMORY.md");
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&memory)
        {
            Ok(mut file) => io::Write::write_all(&mut file, MEMORY_SEED.as_bytes())?,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        fs::write(conversation.join("AGENTS.md"), self.render(&memory))?;
        fs::write(conversation.join("CLAUDE.md"), "@AGENTS.md\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "10000000-0000-4000-8000-000000000001";

    #[test]
    fn chats_of_one_bot_share_memory_and_updates_keep_it() {
        let root = tempfile::tempdir().unwrap();
        let first = root.path().join("management-agent-1");
        let second = root.path().join("management-agent-2");
        let bot = BotInstructions::new(ID, "Scout", "Watch CI").unwrap();
        bot.write(root.path(), &first).unwrap();
        let memory = root.path().join("bots").join(ID).join("MEMORY.md");
        fs::write(&memory, "remember this").unwrap();
        BotInstructions::new(ID, "Scout", "Watch releases")
            .unwrap()
            .write(root.path(), &second)
            .unwrap();
        assert_eq!(fs::read_to_string(&memory).unwrap(), "remember this");
        let read = |dir: &Path| fs::read_to_string(dir.join("AGENTS.md")).unwrap();
        assert!(read(&first).contains("Watch CI"));
        assert!(read(&second).contains("Watch releases"));
        for dir in [&first, &second] {
            assert!(read(dir).contains(&memory.display().to_string()));
        }
    }

    #[test]
    fn identity_and_text_are_bounded() {
        assert!(BotInstructions::new("../escape", "Scout", "").is_none());
        assert!(BotInstructions::new(ID, "  ", "").is_none());
        assert!(BotInstructions::new(ID, "a\nb", "").is_none());
        assert!(BotInstructions::new(ID, "Scout", &"x".repeat(MAX_PURPOSE + 1)).is_none());
    }
}
