use super::super::agent_models::{Model, Offered};
use super::super::terminal_model_choices::{
    announced_setting, choices, common_efforts, find_choice, shown_setting, Choice,
};

fn offered(models: &[(&str, &str, Option<&str>)]) -> Offered {
    Offered {
        models: models
            .iter()
            .map(|(id, name, cost)| Model {
                id: (*id).into(),
                name: (*name).into(),
                efforts: None,
                cost: cost.map(str::to_owned),
            })
            .collect(),
        complete: true,
        problem: None,
    }
}

fn agy() -> Vec<Choice> {
    let models = [
        ("gemini-helium-high", "Gemini Helium (High)", None),
        ("gemini-helium-xhigh", "Gemini Helium (XHigh)", None),
        ("gemini-helium-low", "Gemini Helium (Low)", None),
        ("gemini-carbon-low", "Gemini Carbon (Low)", None),
        ("gemini-carbon-high", "Gemini Carbon (High)", None),
        ("orchestrator", "Orchestrator", None),
    ];
    choices("agy", &offered(&models))
}

fn lines(text: &str) -> Vec<String> {
    text.lines().map(str::to_owned).collect()
}

#[test]
fn a_model_of_agy_is_listed_once_with_its_levels() {
    let agy = agy();
    let ids: Vec<&str> = agy.iter().map(|choice| choice.id.as_str()).collect();
    assert_eq!(ids, ["gemini-helium", "gemini-carbon", "orchestrator"]);
    assert_eq!(agy[0].name, "Gemini Helium");
    assert_eq!(agy[0].efforts.as_deref().unwrap(), ["low", "high", "xhigh"]);
    assert_eq!(agy[2].efforts.as_deref().unwrap(), [""; 0]);
    assert_eq!(common_efforts(&agy).unwrap(), ["low", "high"]);
    // An app that was open before the update still sends this name.
    let (choice, level) = find_choice(&agy, "gemini-helium-xhigh").unwrap();
    assert_eq!(
        (choice.id.as_str(), level),
        ("gemini-helium", Some("xhigh"))
    );
}

#[test]
fn devin_lists_no_variant_that_costs_more_and_names_the_price() {
    let models = [
        ("swe-2-flash-high", "SWE-2 Flash High", Some("Free")),
        ("swe-2-flash-low", "SWE-2 Flash Low", Some("Free")),
        (
            "swe-2-flash-high-priority",
            "SWE-2 Flash High Priority",
            Some("$1"),
        ),
        ("gpt-6-luna-xhigh", "GPT-6 Luna Extra High", Some("$5")),
    ];
    let devin = choices("devin", &offered(&models));
    assert_eq!(devin.len(), 2);
    assert!(devin[0].is_free(Some("high")) && !devin[1].is_free(Some("xhigh")));
    assert_eq!(devin[0].view()["paid"], false);
    assert_eq!(devin[1].view()["paid"], true);
    assert_eq!(devin[1].view()["cost"], "$5");
    assert_eq!(devin[1].name, "GPT-6 Luna");
    assert_eq!(devin[1].id, "gpt-6-luna");
}

#[test]
fn the_present_setting_is_read_below_the_input_only() {
    let shown = |agent: &str, text: &str, all: &[Choice]| {
        shown_setting(agent, &lines(text), all).map(|(id, level)| (id, level.unwrap_or_default()))
    };
    let is = |id: &str, level: &str| Some((id.to_owned(), level.to_owned()));
    assert_eq!(
        shown(
            "agy",
            "x · Gemini Carbon · low\n>\n? for shortcuts      auto · Gemini Helium · xhigh",
            &agy()
        ),
        is("gemini-helium", "xhigh")
    );
    assert_eq!(shown("agy", "x · Gemini Carbon · low\n>\n", &agy()), None);
    let codex = choices("codex", &offered(&[("gpt-6-luna", "GPT-6-Luna", None)]));
    assert_eq!(
        shown(
            "codex",
            "› Ask Codex to do anything\n\n  GPT-6-Luna xhigh  ·  C:\\work",
            &codex
        ),
        is("gpt-6-luna", "xhigh")
    );
    let devin = choices(
        "devin",
        &offered(&[("swe-2-1-max", "SWE-2.1 Max", Some("Free"))]),
    );
    assert_eq!(
        shown(
            "devin",
            "❭ Ask Devin\n────\nSWE-2.1 Max  ·  bypass   Use Shift+Tab",
            &devin
        ),
        is("swe-2-1", "max")
    );
    assert_eq!(
        announced_setting(
            &lines("• Model changed to gpt-6-luna low for this conversation"),
            &codex
        ),
        Some(("gpt-6-luna".into(), Some("low".into())))
    );
}
