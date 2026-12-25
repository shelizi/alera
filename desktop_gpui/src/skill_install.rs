//! Fixed Classic installer commands. No user-provided shell text is executed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkillScope { All, Cli, Orchestration, AgentProfiles }
impl SkillScope {
    pub const fn id(self)->&'static str { match self { Self::All=>"all",Self::Cli=>"cli",Self::Orchestration=>"orchestration",Self::AgentProfiles=>"agentProfiles" } }
    pub const fn title(self)->&'static str {match self{Self::All=>"All Alera Skills",Self::Cli=>"Alera CLI Skill",Self::Orchestration=>"Alera Orchestration Skill",Self::AgentProfiles=>"Agent Profiles Skill"}}
    pub const fn skills(self)->&'static [&'static str] {match self{Self::All=>&["cli","orchestration"],Self::Cli=>&["cli"],Self::Orchestration=>&["orchestration"],Self::AgentProfiles=>&["agentProfiles"]}}
    pub fn from_title(title:&str)->Option<Self>{match title{"All Alera Skills"=>Some(Self::All),"Alera CLI Skill"=>Some(Self::Cli),"Alera Orchestration Skill"=>Some(Self::Orchestration),"Agent Profiles Skill"=>Some(Self::AgentProfiles),_=>None}}
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Runner { #[default] Auto, Npx, Bunx }
impl Runner {
    pub const fn id(self)->&'static str {match self{Self::Auto=>"auto",Self::Npx=>"npx",Self::Bunx=>"bunx"}}
    pub const fn label(self)->&'static str {match self{Self::Auto=>"Auto",Self::Npx=>"npx",Self::Bunx=>"bunx"}}
}
pub fn package(skill:&str)->Option<&'static str>{
    match skill{"cli"=>Some("alera-cli"),"orchestration"=>Some("alera-orchestration"),"agentProfiles"=>Some("alera-agent-profiles"),_=>None}
}
pub fn install_command(scope:SkillScope,runner:Runner,windows:bool)->String{
    scope.skills().iter().map(|skill|{
        let tail=format!("skills add https://github.com/leynier/alera --skill {} --agent codex --global --yes",package(skill).unwrap());
        match runner{
            Runner::Npx=>format!("npx {tail}"),
            Runner::Bunx=>format!("bunx {tail}"),
            Runner::Auto if windows=>format!("if (Get-Command npx -ErrorAction SilentlyContinue) {{ npx {tail} }} else {{ bunx {tail} }}"),
            Runner::Auto=>format!("npx {tail} || bunx {tail}"),
        }
    }).collect::<Vec<_>>().join("; ")
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn all_core_only_and_exact_classic_scope(){
        let command=install_command(SkillScope::All,Runner::Npx,true);
        assert_eq!(command,"npx skills add https://github.com/leynier/alera --skill alera-cli --agent codex --global --yes; npx skills add https://github.com/leynier/alera --skill alera-orchestration --agent codex --global --yes");
        assert!(!command.contains("alera-agent-profiles"));
        assert_eq!(SkillScope::AgentProfiles.skills(),&["agentProfiles"]);
    }
    #[test]
    fn auto_copy_is_compatible_with_windows_powershell_and_unix(){
        let windows=install_command(SkillScope::Cli,Runner::Auto,true);
        assert!(windows.starts_with("if (Get-Command npx"));
        assert!(!windows.contains("||")&&!windows.contains('\n'));
        let unix=install_command(SkillScope::AgentProfiles,Runner::Auto,false);
        assert!(unix.contains(" || bunx "));
        assert!(unix.contains("--skill alera-agent-profiles --agent codex --global --yes"));
    }
    #[test]
    fn only_catalog_titles_and_fixed_packages_resolve(){
        assert_eq!(SkillScope::from_title("Alera CLI Skill"),Some(SkillScope::Cli));
        assert_eq!(SkillScope::from_title("Alera Orchestration Skill"),Some(SkillScope::Orchestration));
        assert_eq!(SkillScope::Orchestration.skills(),&["orchestration"]);
        assert_eq!(SkillScope::from_title("Unknown"),None);
        assert_eq!(package("unknown"),None);
    }
}
