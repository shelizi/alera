//! Same upstream support repository and authenticated gh API as Classic.
//! Never star implicitly; all write calls are initiated by the settings button.
use std::{io::{self,Read},process::Stdio,time::Duration};

pub const REPOSITORY_URL:&str="https://github.com/leynier/alera";
const STAR_PATH:&str="user/starred/leynier/alera";

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum StarStatus{Starred,NotStarred,Unavailable}

fn request_args(write:bool)->Vec<&'static str>{
    let mut args=vec!["api","--hostname","github.com","--silent","-i"];
    if write{args.extend(["-X","PUT"]);}
    args.push(STAR_PATH);args
}
fn status_from_output(success:bool,output:&str)->StarStatus{
    if success{return StarStatus::Starred;}
    if output.lines().any(|line|line.starts_with("HTTP/")&&line.split_whitespace().nth(1)==Some("404"))
        ||output.contains("(HTTP 404)") {StarStatus::NotStarred}else{StarStatus::Unavailable}
}
fn call(write:bool)->io::Result<StarStatus>{
    let home=std::env::var_os(if cfg!(windows){"USERPROFILE"}else{"HOME"}).map(std::path::PathBuf::from)
        .filter(|p|p.is_absolute()&&p.is_dir()).ok_or_else(||io::Error::other("User home unavailable"))?;
    let path=std::env::var_os("PATH").ok_or_else(||io::Error::other("GitHub CLI unavailable"))?;
    let exe=std::env::split_paths(&path).filter(|p|p.is_absolute())
        .map(|p|p.join(if cfg!(windows){"gh.exe"}else{"gh"})).find(|p|p.is_file())
        .ok_or_else(||io::Error::other("GitHub CLI unavailable"))?;
    let mut command=alera_core::child_process::windowless_command(exe);
    command.args(request_args(write)).current_dir(&home)
        .env("GH_PROMPT_DISABLED","1").env("GH_NO_UPDATE_NOTIFIER","1")
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child=command.spawn()?;
    fn read(mut pipe:impl Read)->io::Result<String>{
        let mut kept=Vec::new();let mut buf=[0_u8;4096];
        loop{let n=pipe.read(&mut buf)?;if n==0{break;}let take=n.min(16384_usize.saturating_sub(kept.len()));kept.extend_from_slice(&buf[..take]);}
        Ok(String::from_utf8_lossy(&kept).into_owned())
    }
    let stdout=child.stdout.take().ok_or_else(||io::Error::other("gh stdout unavailable"))?;
    let stderr=child.stderr.take().ok_or_else(||io::Error::other("gh stderr unavailable"))?;
    let a=std::thread::spawn(move||read(stdout));let b=std::thread::spawn(move||read(stderr));
    let exit=crate::runtime_bridge::wait_with_timeout(&mut child,Duration::from_secs(15));
    let out=a.join().map_err(|_|io::Error::other("gh read failed"))??;
    let err=b.join().map_err(|_|io::Error::other("gh read failed"))??;
    let status=status_from_output(exit?.success(),&format!("{out}\n{err}"));
    Ok(status)
}
pub fn check()->StarStatus{call(false).unwrap_or(StarStatus::Unavailable)}
pub fn star()->StarStatus{
    // Confirm the write against the same authenticated API rather than just
    // interpreting process creation as success.
    if call(true).ok()==Some(StarStatus::Starred){check()}else{StarStatus::Unavailable}
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn requests_are_fixed_to_upstream_and_explicit_put(){
        assert_eq!(request_args(false),vec!["api","--hostname","github.com","--silent","-i",STAR_PATH]);
        assert_eq!(request_args(true),vec!["api","--hostname","github.com","--silent","-i","-X","PUT",STAR_PATH]);
    }
    #[test]fn only_confirmed_status_counts(){
        assert_eq!(status_from_output(true,""),StarStatus::Starred);
        assert_eq!(status_from_output(false,"HTTP/2.0 404 Not Found"),StarStatus::NotStarred);
        assert_eq!(status_from_output(false,"HTTP/2.0 401 Unauthorized"),StarStatus::Unavailable);
        assert_eq!(status_from_output(false,"network timeout"),StarStatus::Unavailable);
    }
}
