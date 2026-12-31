//! The screens are what the installed programs drew on 2026-12-31, with earlier
//! messages above the menu.
use super::super::agent_key_screen::{classify_screen, render_terminal_screen, ScreenDecision};
use super::super::terminal_model_picker::{menu_is_open, open_picker, Page};
use super::super::terminal_model_picker_steps::{
    next_action, PickerAction, PickerProgress, PickerTarget, LEVEL_NOT_OFFERED, LEVEL_UNKNOWN,
    MODES_CHANGE, NOT_FOUND, NOT_FREE, OTHER_MENU,
};

const RULE: &str = "────────────────────────────────────────";

fn rows(text: &str) -> Vec<String> {
    text.lines().map(str::to_owned).collect()
}

fn agy(models: &[&str], selected: usize, level: usize, levels: &[&str], count: &str) -> String {
    let mut text = format!(
        "> 改一下 1. 第一項\n  縮排的文字\n> /model\n  ⎿  Exited /model command\n{RULE}\n>\n{RULE}\nSwitch Model\nSearch:\n{RULE}\n"
    );
    for (at, model) in models.iter().enumerate() {
        let mark = if at == selected { "> " } else { "  " };
        text += &format!("{mark}{model}\n");
    }
    if !levels.is_empty() {
        let knobs: Vec<&str> = (0..levels.len())
            .map(|at| if at == level { "◉" } else { "●" })
            .collect();
        text += &format!(
            "\nEffort\n  ◂ {} ▸\n    {}\nExtra-deep reasoning for demanding problems\n",
            knobs.join("━━━"),
            levels.join("  ")
        );
    }
    text + &format!(
        "[{count} items]\nKeyboard: ↑/↓ Navigate  ←/→ Effort  enter Select  esc Go Back\n                    auto · Gemini Helium · xhigh"
    )
}

const AGY_MODELS: &[&str] = &[
    "Gemini Neon",
    "Gemini Carbon",
    "Gemini Helium (current)",
    "Gemini Hydrogen",
    "Orchestrator",
    "Claude Opus 5.5",
];
const FOUR: &[&str] = &["low", "medium", "high", "xhigh"];

fn codex_models(selected: usize) -> String {
    let models = [
        "GPT-6.3-Astra            Our most capable and intuitive model.",
        "GPT-6.2-Astra            Previous generation model.",
        "GPT-6-Luna (current)     Fast and affordable model for easier tasks.",
    ];
    let mut text =
        "› 使用者原話：先前的訊息\n\n• 1. 不是選項\n  2. 也不是\n\n  Select Model and Effort\n\n"
            .to_owned();
    for (at, model) in models.iter().enumerate() {
        let mark = if at == selected { "›" } else { " " };
        text += &format!("{mark} {}. {model}\n", at + 6);
    }
    text + "  ↓\n\n  enter select · esc back"
}

fn codex_levels(selected: usize) -> String {
    let levels = [
        "Low                    Fast responses with lighter reasoning",
        "Medium (default)       Balances speed and depth",
        "High                   Greater depth",
        "Extra high (current)   Extra depth",
        "More reasoning…        Max consumes usage limits faster",
    ];
    let mut text = "› Earlier message\n\n  Select Reasoning Level for GPT-6-Luna\n\n".to_owned();
    for (at, level) in levels.iter().enumerate() {
        let mark = if at == selected { "›" } else { " " };
        text += &format!("{mark} {}. {level}\n", at + 1);
    }
    text + "\n  enter session · esc back"
}

fn devin(selected: usize, level: &str, fast: &str, price: &str) -> String {
    let families = ["SWE-2 Flash", "GPT-6 Luna"];
    let mut text = format!(
        "┃ /model 11:33\n● D:\\work\\project\n{RULE}\n/ Type to search\n{RULE}\n↑ more above\nRecently Used\n"
    );
    for (at, family) in families.iter().enumerate() {
        text += &match at == selected {
            true => format!("┃ {family}   ← ◼◼◼ → {level}\n"),
            false => format!("  {family}     ◼◼◼◼◼◼   Medium\n"),
        };
    }
    text + &format!(
        "Recommended\n↓ more below\nFast Mode {fast}   Priority Off\n{price}\n✱ New ✱ Promotion ✱ Beta\n↑↓ select · tab fast mode · ←→ reasoning effort · ↵ confirm · esc cancel"
    )
}

fn target(model: Option<(&str, &str)>, effort: Option<&str>) -> PickerTarget {
    PickerTarget {
        model: model.map(|(id, name)| (id.into(), name.into())),
        effort: effort.map(str::to_owned),
        ..PickerTarget::default()
    }
}

fn act(screen: &str, target: &PickerTarget, progress: &mut PickerProgress) -> PickerAction {
    let picker = open_picker(&rows(screen)).expect("the menu is open");
    let (action, next) = next_action(&picker, target, progress);
    *progress = next;
    action
}

#[test]
fn only_the_open_menu_counts() {
    let picker = open_picker(&rows(&agy(AGY_MODELS, 2, 3, FOUR, "1-6 of 7"))).unwrap();
    assert_eq!(picker.page, Page::Agy);
    assert_eq!(picker.rows.len(), 6);
    assert_eq!(picker.rows.iter().filter(|row| row.selected).count(), 1);
    assert!(picker.rows[2].selected && picker.rows[2].current);
    assert_eq!(picker.rows[2].label, "Gemini Helium");
    assert_eq!(picker.level, Some("xhigh"));
    assert!(picker.below && !picker.above);

    let picker = open_picker(&rows(&codex_models(2))).unwrap();
    assert_eq!(picker.rows.len(), 3);
    assert_eq!(picker.rows[2].label, "GPT-6-Luna");
    assert!(picker.rows[2].selected && picker.rows[2].current);
    assert!(picker.above && picker.below);

    // It was closed, or an Agent only wrote about it.
    let closed = format!(
        "{}\n{RULE}\n>\n{RULE}\n? for shortcuts",
        agy(AGY_MODELS, 2, 3, FOUR, "1-6 of 7")
    );
    assert_eq!(open_picker(&rows(&closed)), None);
    let quoted = format!("{}\n\n› Ask Codex to do anything", codex_models(2));
    assert_eq!(open_picker(&rows(&quoted)), None);
    assert!(!menu_is_open("codex", &rows(&quoted)));
    let drawing = codex_models(2).replace("  enter select · esc back", "");
    assert_eq!(open_picker(&rows(&drawing)), None);
}

#[test]
fn a_narrow_terminal_wraps_the_key_help() {
    let narrow = agy(AGY_MODELS, 2, 3, FOUR, "1-6 of 7")
        .replace("  enter Select", "\nenter Select")
        .replace("esc Go Back", "esc Go\nBack");
    assert!(open_picker(&rows(&narrow)).is_some());
}

#[test]
fn agy_sets_model_and_level_in_one_menu() {
    let wanted = target(Some(("gemini-4-neon", "Gemini Neon")), Some("medium"));
    let mut progress = PickerProgress::default();
    let mut look = |row, level| {
        act(
            &agy(AGY_MODELS, row, level, FOUR, "1-6 of 7"),
            &wanted,
            &mut progress,
        )
    };
    assert_eq!(look(2, 3), PickerAction::Key("Up"));
    assert_eq!(look(1, 3), PickerAction::Key("Up"));
    assert_eq!(look(0, 3), PickerAction::Key("Left"));
    assert_eq!(look(0, 2), PickerAction::Key("Left"));
    assert_eq!(look(0, 1), PickerAction::Enter { last: true });
}

#[test]
fn agy_keeps_what_was_not_asked_for() {
    let model = target(Some(("gemini-4-hydrogen", "Gemini Hydrogen")), None);
    let mut progress = PickerProgress::default();
    let screen = |row, level| agy(AGY_MODELS, row, level, FOUR, "1-6 of 7");
    assert_eq!(
        act(&screen(2, 3), &model, &mut progress),
        PickerAction::Key("Down")
    );
    // The other model remembered a level of its own.
    assert_eq!(
        act(&screen(3, 1), &model, &mut progress),
        PickerAction::Key("Right")
    );
    assert_eq!(
        act(&screen(3, 2), &model, &mut progress),
        PickerAction::Key("Right")
    );
    assert_eq!(
        act(&screen(3, 3), &model, &mut progress),
        PickerAction::Enter { last: true }
    );

    let level = target(None, Some("low"));
    let mut progress = PickerProgress::default();
    assert_eq!(
        act(&screen(2, 1), &level, &mut progress),
        PickerAction::Key("Left")
    );
    assert_eq!(
        act(&screen(2, 0), &level, &mut progress),
        PickerAction::Enter { last: true }
    );

    // Gemini Carbon has no xhigh, so it is not chosen with another level.
    let carbon = target(Some(("gemini-carbon", "Gemini Carbon")), None);
    let mut progress = PickerProgress::default();
    act(&screen(2, 3), &carbon, &mut progress);
    let three = agy(AGY_MODELS, 1, 2, &FOUR[..3], "1-6 of 7");
    assert_eq!(
        act(&three, &carbon, &mut progress),
        PickerAction::Fail(LEVEL_NOT_OFFERED)
    );
}

#[test]
fn a_model_outside_the_visible_part_is_looked_for() {
    let wanted = target(Some(("last", "GPT-OSS 120B")), Some("low"));
    let mut progress = PickerProgress::default();
    let first = agy(AGY_MODELS, 5, 0, FOUR, "1-6 of 7");
    assert_eq!(
        act(&first, &wanted, &mut progress),
        PickerAction::Key("Down")
    );
    let mut end = AGY_MODELS[1..].to_vec();
    end.push("GPT-OSS 120B");
    let found = agy(&end, 5, 0, FOUR, "2-7 of 7");
    assert_eq!(
        act(&found, &wanted, &mut progress),
        PickerAction::Enter { last: true }
    );

    // First to the end, then back to the beginning.
    let missing = target(Some(("none", "Gemini Xenon")), Some("low"));
    let mut progress = PickerProgress::default();
    assert_eq!(
        act(&found, &missing, &mut progress),
        PickerAction::Key("Up")
    );
    assert_eq!(
        act(&first, &missing, &mut progress),
        PickerAction::Fail(NOT_FOUND)
    );
}

#[test]
fn codex_sets_the_level_on_its_second_page() {
    let wanted = target(Some(("gpt-6.2-astra", "GPT-6.2-Astra")), Some("low"));
    let mut progress = PickerProgress::default();
    assert_eq!(
        act(&codex_models(2), &wanted, &mut progress),
        PickerAction::Key("Up")
    );
    assert_eq!(
        act(&codex_models(1), &wanted, &mut progress),
        PickerAction::Enter { last: false }
    );
    // The first page may still be there for a moment.
    assert_eq!(
        act(&codex_models(1), &wanted, &mut progress),
        PickerAction::Wait
    );
    // It asks about another model than the one that was chosen.
    assert_eq!(
        act(&codex_levels(3), &wanted, &mut progress),
        PickerAction::Fail(OTHER_MENU)
    );

    let level = target(None, Some("low"));
    let mut progress = PickerProgress::default();
    assert_eq!(
        act(&codex_models(2), &level, &mut progress),
        PickerAction::Enter { last: false }
    );
    assert_eq!(
        act(&codex_levels(1), &level, &mut progress),
        PickerAction::Key("Up")
    );
    assert_eq!(
        act(&codex_levels(0), &level, &mut progress),
        PickerAction::Enter { last: true }
    );
}

#[test]
fn codex_keeps_its_level_and_finds_max_one_page_further() {
    let mut keep = target(Some(("gpt-6-luna", "GPT-6-Luna")), None);
    let mut progress = PickerProgress::default();
    act(&codex_models(2), &keep, &mut progress);
    assert_eq!(
        act(&codex_levels(1), &keep, &mut progress.clone()),
        PickerAction::Fail(LEVEL_UNKNOWN)
    );
    keep.keep = Some("xhigh".into());
    assert_eq!(
        act(&codex_levels(3), &keep, &mut progress),
        PickerAction::Enter { last: true }
    );

    let max = target(None, Some("max"));
    let mut progress = PickerProgress::default();
    act(&codex_models(2), &max, &mut progress);
    assert_eq!(
        act(&codex_levels(3), &max, &mut progress),
        PickerAction::Key("Down")
    );
    assert_eq!(
        act(&codex_levels(4), &max, &mut progress),
        PickerAction::Enter { last: false }
    );
    let advanced = "  Advanced Reasoning\n  ⚠ Consumes usage limits faster\n\n› 1. Max     For difficult problems\n  2. Ultra   For demanding work\n\n  enter session · esc back";
    assert_eq!(
        act(advanced, &max, &mut progress),
        PickerAction::Enter { last: true }
    );
    assert_eq!(
        act(advanced, &max, &mut PickerProgress::default()),
        PickerAction::Fail(OTHER_MENU)
    );
}

#[test]
fn a_question_of_codex_after_the_choice_is_still_open() {
    let question = "  Apply reasoning change\n\n› 1. Apply to Plan mode override\n  2. Apply to global default and Plan mode override\n\n  enter select · esc back";
    assert_eq!(open_picker(&rows(question)), None);
    assert!(menu_is_open("codex", &rows(question)));
}

#[test]
fn devin_searches_and_never_turns_on_what_costs_more() {
    const FREE: &str = "FREE · no quota consumed";
    let mut swe = target(Some(("swe-2-flash", "SWE-2 Flash")), Some("medium"));
    swe.free = true;
    let mut progress = PickerProgress::default();
    let picker = open_picker(&rows(&devin(0, "High", "Off", FREE))).unwrap();
    assert_eq!(picker.rows.iter().filter(|row| row.selected).count(), 1);
    assert!(picker.free && picker.modes == (false, false));
    assert_eq!(
        act(&devin(1, "High", "Off", FREE), &swe, &mut progress),
        PickerAction::Key("Up")
    );
    assert_eq!(
        act(&devin(0, "High", "Off", FREE), &swe, &mut progress),
        PickerAction::Key("Left")
    );
    let there = progress.clone();
    let at = |fast, price| act(&devin(0, "Medium", fast, price), &swe, &mut there.clone());
    assert_eq!(at("Off", FREE), PickerAction::Enter { last: true });
    assert_eq!(at("On", FREE), PickerAction::Fail(MODES_CHANGE));
    assert_eq!(at("Off", "$5 / MTok In"), PickerAction::Fail(NOT_FREE));
    // From high past medium to low: this model has no medium.
    assert_eq!(
        act(&devin(0, "Low", "Off", FREE), &swe, &mut progress),
        PickerAction::Fail(LEVEL_NOT_OFFERED)
    );

    let other = target(Some(("glm-5", "GLM-5")), None);
    let mut progress = PickerProgress::default();
    assert_eq!(
        act(&devin(0, "High", "Off", FREE), &other, &mut progress),
        PickerAction::Type("GLM-5".into())
    );
}

#[test]
fn a_model_menu_is_no_question_about_permission() {
    let classify = |text: &str| {
        let raw = text.replace('\n', "\r\n");
        let screen = render_terminal_screen(1, raw.as_bytes(), (120, 40)).unwrap();
        classify_screen(&screen, &[])
    };
    let free = devin(0, "High", "Off", "FREE · no quota consumed");
    assert_eq!(classify(&free), ScreenDecision::AllowedMenu);
    let paid = devin(0, "High", "Off", "$5 / MTok In · $25 / MTok Out");
    assert!(matches!(
        classify(&paid),
        ScreenDecision::DismissOnly { .. }
    ));
    let menu = agy(AGY_MODELS, 2, 3, FOUR, "1-6 of 7");
    let above = format!("Permission required: run command\nUpgrade to Pro\n{menu}");
    assert_eq!(classify(&above), ScreenDecision::AllowedMenu);
    // Without the menu the same words still stop everything.
    assert!(matches!(
        classify("Permission required: run command\n1. Allow once\n↵ confirm · esc cancel"),
        ScreenDecision::Blocked { .. }
    ));
}
