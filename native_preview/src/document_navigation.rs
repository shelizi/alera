//! Experimental Word-only UIA navigation. No FindText (the Office preview
//! provider can fail catastrophically), global input, Office automation, or
//! changes to the document. Never move unless the rendered range is verified.
use crate::document_search::SearchHit;
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString, io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    os::windows::process::CommandExt,
    sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc},
    thread, time::{Duration, Instant},
};
use windows::{core::BOOL, Win32::{
    Foundation::{HWND, LPARAM, RECT},
    System::{
        Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED},
        Ole::{SafeArrayDestroy, SafeArrayGetDim, SafeArrayGetElement, SafeArrayGetLBound, SafeArrayGetUBound},
    },
    UI::{
        Accessibility::{
            CUIAutomation, IUIAutomation, IUIAutomationTextPattern, IUIAutomationTextRange,
            TextPatternRangeEndpoint_End, TextPatternRangeEndpoint_Start, TextUnit_Character,
            UIA_DocumentControlTypeId, UIA_TextPatternId,
        },
        HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
        WindowsAndMessaging::{
            EnumChildWindows, GetClassNameW, GetParent, GetWindow, GetWindowRect,
            GetWindowThreadProcessId, IsChild, IsWindow, IsWindowVisible, GW_CHILD,
        },
    },
}};

pub const NAVIGATION_FLAG: &str = "--native-document-navigate";
const MAX_RENDERED_TEXT: i32 = 1_048_576;
const MAX_REQUEST: usize = 4096;
const DEADLINE: Duration = Duration::from_secs(8);
const LAYOUT_SETTLE: Duration = Duration::from_millis(300);
const VISIBLE_CONFIRMATION: Duration = Duration::from_millis(1500);
#[path = "word_highlight.rs"]
mod highlight;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum NavigationStatus {
    Idle = 0,
    Pending = 1,
    Located = 2,
    NotAvailable = 3,
    Ambiguous = 4,
    Failed = 5,
    TimedOut = 6,
}
impl NavigationStatus {
    pub fn message(self) -> &'static str {
        match self {
            Self::Idle => "",
            Self::Pending => "Locating in Word preview…",
            Self::Located => "Located in Word preview.",
            Self::NotAvailable => "Native location is unavailable for this match.",
            Self::Ambiguous => "Could not uniquely verify the rendered match.",
            Self::Failed => "Native location failed; use the search result above.",
            Self::TimedOut => "Native location timed out; use the search result above.",
        }
    }
    fn from_code(code: Option<i32>) -> Self {
        match code {
            Some(2) => Self::Located,
            Some(3) => Self::NotAvailable,
            Some(4) => Self::Ambiguous,
            Some(6) => Self::TimedOut,
            _ => Self::Failed,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NavigationHit {
    pub location: String,
    pub before: String,
    pub matched: String,
    pub after: String,
}
impl From<&SearchHit> for NavigationHit {
    fn from(hit: &SearchHit) -> Self {
        Self { location: hit.location.clone(), before: hit.before.clone(),
            matched: hit.matched.clone(), after: hit.after.clone() }
    }
}
impl NavigationHit {
    fn valid(&self) -> bool {
        self.location.strip_prefix("Document · Paragraph ")
            .and_then(|p| p.parse::<usize>().ok()).is_some_and(|p| p > 0)
            && !self.matched.is_empty() && self.matched.chars().count() <= 256
            && self.before.chars().count() <= 49 && self.after.chars().count() <= 49
            && !self.before.contains('\0') && !self.matched.contains('\0') && !self.after.contains('\0')
    }
}
pub fn supports_navigation(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("docx"))
}

/// Search the *rendered* document text with the exact source snippet. If
/// formatting/fields/headers differ or the snippet is repeated, fail closed.
fn verified_offset(text: &str, hit: &NavigationHit) -> Result<(usize, usize), NavigationStatus> {
    if !hit.valid() { return Err(NavigationStatus::NotAvailable); }
    let before = hit.before.strip_prefix('…').unwrap_or(&hit.before);
    let after = hit.after.strip_suffix('…').unwrap_or(&hit.after);
    let needle = format!("{before}{}{after}", hit.matched);
    let mut found = None;
    // Use every character boundary, including overlapping repeated snippets.
    // memmem-like match_indices is fine for finding the candidate; check
    // overlap separately so e.g. "aa" in "aaa" is not treated as unique.
    for (offset, _) in text.match_indices(&needle) {
        if found.is_some() { return Err(NavigationStatus::Ambiguous); }
        found = Some(offset);
    }
    let offset = found.ok_or(NavigationStatus::NotAvailable)?;
    let next = offset + text[offset..].chars().next().unwrap().len_utf8();
    if text[next..].contains(&needle) { return Err(NavigationStatus::Ambiguous); }
    let start = offset + before.len();
    let end = start + hit.matched.len();
    Ok((start, end))
}

#[derive(Clone, Copy)]
struct OwnedTarget { anchor: usize, owner_pid: u32, host: usize, host_pid: u32 }
impl OwnedTarget {
    fn capture(anchor: usize) -> Option<Self> {
        let anchor_hwnd = HWND(anchor as *mut _);
        let owner_pid = std::process::id();
        if process_id(anchor_hwnd) != Some(owner_pid) { return None; }
        let host = unsafe { GetWindow(anchor_hwnd, GW_CHILD).ok()? };
        let host_pid = process_id(host)?;
        let result = Self { anchor, owner_pid, host: host.0 as usize, host_pid };
        result.valid().then_some(result)
    }
    fn valid(self) -> bool {
        let anchor = HWND(self.anchor as *mut _);
        let host = HWND(self.host as *mut _);
        self.owner_pid != 0 && self.host_pid != self.owner_pid
            && process_id(anchor) == Some(self.owner_pid)
            && process_id(host) == Some(self.host_pid)
            && unsafe { GetParent(host).ok() == Some(anchor)
                && IsWindowVisible(anchor).as_bool() && IsWindowVisible(host).as_bool() }
    }
    fn contains(self, hwnd: HWND, pid: u32) -> bool {
        self.valid() && process_id(hwnd) == Some(pid)
            && unsafe { IsChild(HWND(self.host as *mut _), hwnd).as_bool() && IsWindowVisible(hwnd).as_bool() }
    }
}
fn process_id(hwnd: HWND) -> Option<u32> {
    let mut pid = 0;
    if unsafe { IsWindow(Some(hwnd)).as_bool() && GetWindowThreadProcessId(hwnd, Some(&mut pid)) != 0 } && pid != 0 {
        Some(pid)
    } else { None }
}
fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}
unsafe extern "system" fn word_windows(hwnd: HWND, param: LPARAM) -> BOOL {
    let list = &mut *(param.0 as *mut Vec<HWND>);
    if class_name(hwnd) == "_WwG" { list.push(hwnd); }
    BOOL::from(list.len() < 8)
}

struct Apartment;
impl Drop for Apartment { fn drop(&mut self) { unsafe { CoUninitialize(); } } }

fn reconstruct(doc: &IUIAutomationTextRange, text: &str, start: usize, end: usize)
    -> Option<IUIAutomationTextRange>
{
    // UIA character units can differ from UTF-16 units. Verify the *entire*
    // prefix and final range; try scalar count only if it differs.
    let prefix = &text[..start];
    let matched = &text[start..end];
    let candidates = [
        (prefix.encode_utf16().count(), matched.encode_utf16().count()),
        (prefix.chars().count(), matched.chars().count()),
    ];
    for (offset, count) in candidates {
        let attempt = || -> windows::core::Result<Option<IUIAutomationTextRange>> { unsafe {
            let range = doc.Clone()?;
            range.MoveEndpointByRange(TextPatternRangeEndpoint_End, doc, TextPatternRangeEndpoint_Start)?;
            if range.MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Character, offset as i32)? != offset as i32 {
                return Ok(None);
            }
            if range.GetText(MAX_RENDERED_TEXT)?.to_string() != prefix { return Ok(None); }
            range.MoveEndpointByRange(TextPatternRangeEndpoint_Start, &range, TextPatternRangeEndpoint_End)?;
            if range.MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Character, count as i32)? != count as i32 {
                return Ok(None);
            }
            if range.GetText(1024)?.to_string() != matched { return Ok(None); }
            Ok(Some(range))
        }};
        if let Ok(Some(range)) = attempt() { return Some(range); }
    }
    None
}

fn clip_rectangle(rect: [f64; 4], bounds: RECT) -> Option<RECT> {
    let [x,y,w,h] = rect;
    if !rect.iter().all(|v| v.is_finite()) || w <= 0.0 || h <= 0.0 ||
        !(x+w).is_finite() || !(y+h).is_finite() { return None; }
    let left = x.max(f64::from(bounds.left));
    let top = y.max(f64::from(bounds.top));
    let right = (x+w).min(f64::from(bounds.right));
    let bottom = (y+h).min(f64::from(bounds.bottom));
    (right > left && bottom > top).then(|| RECT {
        left: left.floor() as i32, top: top.floor() as i32,
        right: right.ceil() as i32, bottom: bottom.ceil() as i32,
    })
}

fn visible_rectangles(range: &IUIAutomationTextRange, hwnd: HWND, target: OwnedTarget, trace: bool) -> Option<Vec<RECT>> {
    unsafe {
        let array = match range.GetBoundingRectangles() {
            Ok(array) => array,
            Err(error) => { if trace { eprintln!("word-navigation rectangle HRESULT={:?}",error.code()); } return None; }
        };
        if array.is_null() { if trace { eprintln!("word-navigation rectangle array is null"); } return None; }
        struct Array(*mut windows::Win32::System::Com::SAFEARRAY);
        impl Drop for Array { fn drop(&mut self) { unsafe { let _ = SafeArrayDestroy(self.0); } } }
        let array = Array(array);
        if SafeArrayGetDim(array.0) != 1 { if trace { eprintln!("word-navigation rectangle array is not one-dimensional"); } return None; }
        let low = SafeArrayGetLBound(array.0, 1).ok()?;
        let high = SafeArrayGetUBound(array.0, 1).ok()?;
        let count = high.checked_sub(low)?.checked_add(1)?;
        if count <= 0 || count > 4096 || count % 4 != 0 { if trace { eprintln!("word-navigation rectangle array elements={count}"); } return None; }
        let mut bounds = RECT::default();
        GetWindowRect(hwnd, &mut bounds).ok()?;
        if trace { eprintln!("word-navigation document bounds={bounds:?}"); }
        for ancestor in [target.host,target.anchor] {
            let mut clip = RECT::default();
            GetWindowRect(HWND(ancestor as *mut _),&mut clip).ok()?;
            if trace { eprintln!("word-navigation ancestor bounds={clip:?}"); }
            bounds.left = bounds.left.max(clip.left);
            bounds.top = bounds.top.max(clip.top);
            bounds.right = bounds.right.min(clip.right);
            bounds.bottom = bounds.bottom.min(clip.bottom);
        }
        let mut result = Vec::new();
        for index in (low..=high).step_by(4) {
            let mut rect = [0f64; 4];
            if (0..4).any(|i| SafeArrayGetElement(array.0, &(index + i as i32), (&mut rect[i] as *mut f64).cast()).is_err()) {
                return None;
            }
            if trace { eprintln!("word-navigation rendered rect={rect:?} clipped_to={bounds:?}"); }
            if let Some(rect) = clip_rectangle(rect,bounds) { result.push(rect); }
        }
        (!result.is_empty()).then_some(result)
    }
}

fn mark_verified_range(target: OwnedTarget, hwnd: HWND, pid: u32,
    range: &IUIAutomationTextRange, hit: &NavigationHit, rects: Vec<RECT>) {
    if !target.contains(hwnd,pid) { return; }
    let Some(pulse) = highlight::Pulse::start(target,rects.clone()) else { return; };
    let until = Instant::now() + highlight::DURATION;
    while Instant::now() < until {
        if !target.contains(hwnd,pid) ||
            visible_rectangles(range,hwnd,target,false).as_ref() != Some(&rects) ||
            !unsafe { range.GetText(1024) }.ok().is_some_and(|value| value.to_string() == hit.matched) ||
            !pulse.refresh() { break; }
        thread::sleep(Duration::from_millis(50));
    }
    // Closing the channel removes the marks. Cancellation also terminates
    // this isolated helper, never the real preview process.
}

fn navigate(target: OwnedTarget, hit: &NavigationHit) -> NavigationStatus {
    if !target.valid() || !hit.valid() { return NavigationStatus::NotAvailable; }
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() { return NavigationStatus::Failed; }
        let _apartment = Apartment;
        let Ok(uia): windows::core::Result<IUIAutomation> = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
            else { return NavigationStatus::Failed; };
        let mut windows = Vec::<HWND>::new();
        let _ = EnumChildWindows(Some(HWND(target.host as *mut _)), Some(word_windows), LPARAM((&mut windows as *mut Vec<HWND>) as isize));
        // Do not pick a random document surface or query the desktop tree.
        if windows.len() != 1 { return NavigationStatus::NotAvailable; }
        let hwnd = windows[0];
        let Some(pid) = process_id(hwnd) else { return NavigationStatus::NotAvailable; };
        if !target.contains(hwnd, pid) { return NavigationStatus::NotAvailable; }
        let Ok(element) = uia.ElementFromHandle(hwnd) else { return NavigationStatus::NotAvailable; };
        if element.CurrentControlType().ok() != Some(UIA_DocumentControlTypeId)
            || element.CurrentNativeWindowHandle().ok() != Some(hwnd)
            || element.CurrentProcessId().ok() != Some(pid as i32) {
            return NavigationStatus::NotAvailable;
        }
        let Ok(pattern): windows::core::Result<IUIAutomationTextPattern> = element.GetCurrentPatternAs(UIA_TextPatternId)
            else { return NavigationStatus::NotAvailable; };
        let Ok(doc) = pattern.DocumentRange() else { return NavigationStatus::NotAvailable; };
        let Ok(raw) = doc.GetText(MAX_RENDERED_TEXT + 1) else { return NavigationStatus::NotAvailable; };
        if raw.len() > MAX_RENDERED_TEXT as usize { return NavigationStatus::NotAvailable; }
        let text = raw.to_string();
        let (start,end) = match verified_offset(&text,hit) { Ok(value) => value, Err(status) => return status };
        let Some(range) = reconstruct(&doc,&text,start,end) else { return NavigationStatus::Ambiguous; };
        if !target.contains(hwnd,pid) { return NavigationStatus::NotAvailable; }
        // ScrollIntoView can acknowledge top alignment even though Word's
        // provider still reports no visible rectangles. Try the other
        // alignment of the SAME verified range, never an estimated offset.
        // Both attempts share the original process deadline.
        for align_top in [true,false] {
            if !target.contains(hwnd,pid) { return NavigationStatus::NotAvailable; }
            if !range.GetText(1024).ok().is_some_and(|value| value.to_string() == hit.matched) {
                return NavigationStatus::Ambiguous;
            }
            if let Err(error) = range.ScrollIntoView(align_top) {
                if cfg!(debug_assertions) && std::env::var_os("ALERA_NATIVE_PREVIEW_NAV_DIAGNOSTICS").is_some() {
                    eprintln!("word-navigation scroll HRESULT={:?}", error.code());
                }
                continue;
            }
            let visible_deadline = Instant::now() + VISIBLE_CONFIRMATION;
            loop {
                if !target.contains(hwnd,pid) { return NavigationStatus::NotAvailable; }
                if let Some(rects) = visible_rectangles(&range,hwnd,target,false) {
                    if range.GetText(1024).ok().is_some_and(|value| value.to_string() == hit.matched) {
                        mark_verified_range(target,hwnd,pid,&range,hit,rects);
                        return NavigationStatus::Located;
                    }
                    return NavigationStatus::Ambiguous;
                }
                if Instant::now() >= visible_deadline { break; }
                thread::sleep(Duration::from_millis(50));
            }
        }
        if cfg!(debug_assertions) && std::env::var_os("ALERA_NATIVE_PREVIEW_NAV_DIAGNOSTICS").is_some() {
            eprintln!("word-navigation scrolled without verified visible rectangle");
            let _ = visible_rectangles(&range,hwnd,target,true);
        }
        NavigationStatus::Failed
    }
}

pub(crate) fn run_worker(args: &[OsString]) -> i32 {
    // A hard child-local deadline also covers an unexpected supervisor exit.
    // This process hosts only UIA navigation, never the actual Office preview.
    if thread::Builder::new().name("word-location-deadline".into()).spawn(|| {
        thread::sleep(DEADLINE);
        std::process::exit(NavigationStatus::TimedOut as i32);
    }).is_err() { return NavigationStatus::Failed as i32; }
    if args.len() != 4 { return NavigationStatus::Failed as i32; }
    let parse = |i: usize| args[i].to_str()?.parse::<usize>().ok();
    let (Some(anchor),Some(owner_pid),Some(host),Some(host_pid)) = (parse(0),parse(1),parse(2),parse(3))
        else { return NavigationStatus::Failed as i32; };
    if owner_pid > u32::MAX as usize || host_pid > u32::MAX as usize { return NavigationStatus::Failed as i32; }
    let mut bytes = Vec::new();
    if std::io::stdin().take((MAX_REQUEST+1) as u64).read_to_end(&mut bytes).is_err() || bytes.len() > MAX_REQUEST {
        return NavigationStatus::Failed as i32;
    }
    unsafe { let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); }
    let Ok(hit) = serde_json::from_slice::<NavigationHit>(&bytes) else { return NavigationStatus::Failed as i32; };
    navigate(OwnedTarget { anchor,owner_pid: owner_pid as u32,host,host_pid: host_pid as u32 }, &hit) as i32
}

struct Job { canceled: Arc<AtomicBool>, result: mpsc::Receiver<NavigationStatus> }
impl Job {
    fn start(executable: PathBuf, target: OwnedTarget, hit: NavigationHit, deadline: Instant) -> Option<Self> {
        let request = serde_json::to_vec(&hit).ok()?;
        if request.len() > MAX_REQUEST { return None; }
        let canceled = Arc::new(AtomicBool::new(false));
        let flag = canceled.clone();
        let (tx,result) = mpsc::sync_channel(1);
        thread::Builder::new().name("word-preview-location".into()).spawn(move || {
            let status = supervise(executable,target,&request,&flag,deadline);
            let _ = tx.send(status);
        }).ok()?;
        Some(Self { canceled,result })
    }
    fn cancel(&self) { self.canceled.store(true,Ordering::Relaxed); }
    fn poll(&self) -> Option<NavigationStatus> {
        match self.result.try_recv() {
            Ok(value) => Some(value),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(NavigationStatus::Failed),
        }
    }
}
impl Drop for Job { fn drop(&mut self) { self.cancel(); } }
fn supervise(executable: PathBuf,target: OwnedTarget,request:&[u8],cancel:&AtomicBool,deadline:Instant) -> NavigationStatus {
    if cancel.load(Ordering::Relaxed) || !target.valid() { return NavigationStatus::NotAvailable; }
    if Instant::now() >= deadline { return NavigationStatus::TimedOut; }
    let Ok(mut child) = Command::new(executable).arg(NAVIGATION_FLAG)
        .args([target.anchor.to_string(),target.owner_pid.to_string(),target.host.to_string(),target.host_pid.to_string()])
        .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(
            if cfg!(debug_assertions) && std::env::var_os("ALERA_NATIVE_PREVIEW_NAV_DIAGNOSTICS").is_some() {
                Stdio::inherit()
            } else { Stdio::null() })
        .creation_flags(0x08000000).spawn() else { return NavigationStatus::Failed; };
    let wrote = child.stdin.take().is_some_and(|mut input| input.write_all(request).is_ok());
    let status = loop {
        if !wrote { break NavigationStatus::Failed; }
        if cancel.load(Ordering::Relaxed) || !target.valid() { break NavigationStatus::NotAvailable; }
        if Instant::now() >= deadline { break NavigationStatus::TimedOut; }
        match child.try_wait() {
            Ok(Some(exit)) => return NavigationStatus::from_code(exit.code()),
            Ok(None) => thread::sleep(Duration::from_millis(15)),
            Err(_) => break NavigationStatus::Failed,
        }
    };
    let _ = child.kill();
    let _ = child.wait();
    status
}

/// Per-preview latest-wins queue. An old process is canceled and reaped
/// before launching the newest target, without blocking the UI thread.
pub struct NavigationController {
    pending: Option<NavigationHit>,
    active: Option<Job>,
    status: NavigationStatus,
    requested_at: Option<Instant>,
    visible_since: Option<(usize, RECT, Instant)>,
}
impl Default for NavigationController {
    fn default() -> Self { Self { pending: None, active: None, status: NavigationStatus::Idle, requested_at: None, visible_since: None } }
}
impl NavigationController {
    pub fn status(&self) -> NavigationStatus { self.status }
    pub fn request(&mut self, hit: NavigationHit) -> NavigationStatus {
        self.cancel();
        if !hit.valid() { self.status = NavigationStatus::NotAvailable; }
        else { self.pending = Some(hit); self.status = NavigationStatus::Pending; self.requested_at = Some(Instant::now()); }
        self.status
    }
    pub fn cancel(&mut self) {
        self.pending = None;
        self.requested_at = None;
        self.visible_since = None;
        if let Some(job) = &self.active { job.cancel(); }
        self.status = NavigationStatus::Idle;
    }
    fn observe_anchor(&mut self, visible: Option<(usize, RECT)>) {
        self.visible_since = match (visible, self.visible_since) {
            (Some((current, bounds)), Some((previous, old_bounds, since)))
                if current == previous && bounds == old_bounds => Some((current, bounds, since)),
            (Some((current,bounds)), _) => Some((current,bounds,Instant::now())),
            (None, _) => None,
        };
    }
    /// Always poll the job/deadline, even while a resize temporarily hides
    /// the anchor. Only a ready and visible preview may start a new job.
    pub fn tick(&mut self, executable: &Path, anchor: Option<usize>) -> bool {
        let old = self.status;
        self.observe_anchor(anchor.and_then(|current| {
            let mut bounds = RECT::default();
            unsafe { GetWindowRect(HWND(current as *mut _), &mut bounds).ok()?; }
            (bounds.right > bounds.left && bounds.bottom > bounds.top).then_some((current,bounds))
        }));
        if let Some(status) = self.active.as_ref().and_then(Job::poll) {
            self.active = None;
            if self.pending.is_none() && self.status == NavigationStatus::Pending {
                self.status = status;
                self.requested_at = None;
            }
        }
        // One deadline covers settling, cancellation/reaping of the previous
        // request, and UIA itself. A busy or hidden surface cannot renew it.
        if self.status == NavigationStatus::Pending
            && self.requested_at.is_some_and(|at| at.elapsed() >= DEADLINE) {
            self.cancel();
            self.status = NavigationStatus::TimedOut;
        }
        if self.active.is_none() && self.pending.is_some() {
            // Search results change the toolbar height. Let the renderer apply
            // its new bounds and re-show the HWND before starting UIA. Never
            // consume the hit just because the anchor is temporarily hidden.
            let elapsed = self.requested_at.map_or(Duration::ZERO, |at| at.elapsed());
            let visible_settled = self.visible_since.is_some_and(|(_, _, since)| since.elapsed() >= LAYOUT_SETTLE);
            if elapsed >= LAYOUT_SETTLE && visible_settled {
                if let Some(target) = anchor.and_then(OwnedTarget::capture) {
                    let hit = self.pending.take().unwrap();
                    let deadline = self.requested_at.unwrap() + DEADLINE;
                    self.active = Job::start(executable.to_path_buf(),target,hit,deadline);
                    if self.active.is_none() {
                        self.status = NavigationStatus::NotAvailable;
                        self.requested_at = None;
                    }
                }
            }
        }
        old != self.status
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hit(before:&str,matched:&str,after:&str) -> NavigationHit {
        NavigationHit { location:"Document · Paragraph 1".into(),before:before.into(),matched:matched.into(),after:after.into() }
    }
    #[test]
    fn clips_uia_rectangles_to_preview_bounds() {
        let bounds = RECT { left: -800, top: 10, right: 0, bottom: 600 };
        assert_eq!(clip_rectangle([-810.0, 20.5, 40.1, 15.1],bounds),
            Some(RECT {left:-800,top:20,right:-769,bottom:36}));
        assert_eq!(clip_rectangle([1.0,20.0,10.0,10.0],bounds),None);
        assert_eq!(clip_rectangle([f64::NAN,20.0,10.0,10.0],bounds),None);
        assert_eq!(clip_rectangle([-100.0,20.0,0.0,10.0],bounds),None);
    }
    #[test]
    fn unique_context_and_unicode() {
        let text = "😀前文搜尋後文\r另段搜尋";
        let (start,end) = verified_offset(text,&hit("前文","搜尋","後文")).unwrap();
        assert_eq!(&text[start..end],"搜尋");
        assert_eq!(verified_offset(text,&hit("","搜尋","")),Err(NavigationStatus::Ambiguous));
        assert_eq!(verified_offset("aaa",&hit("","aa","")),Err(NavigationStatus::Ambiguous));
        assert_eq!(verified_offset("abc",&hit("wrong","b","c")),Err(NavigationStatus::NotAvailable));
    }
    #[test]
    fn pending_navigation_expires_without_visible_anchor() {
        let mut navigation = NavigationController::default();
        assert_eq!(navigation.request(hit("", "target", "")), NavigationStatus::Pending);
        assert!(!navigation.tick(Path::new("unused.exe"), None));
        navigation.requested_at = Some(Instant::now() - DEADLINE);
        assert!(navigation.tick(Path::new("unused.exe"), None));
        assert_eq!(navigation.status(), NavigationStatus::TimedOut);
        assert!(navigation.active.is_none());
        assert!(navigation.pending.is_none());
    }
    #[test]
    fn stale_job_cannot_override_replacement_or_extend_deadline() {
        let mut navigation = NavigationController::default();
        navigation.request(hit("", "old", ""));
        let canceled = Arc::new(AtomicBool::new(false));
        let (tx, result) = mpsc::sync_channel(1);
        navigation.pending = None;
        navigation.active = Some(Job { canceled: canceled.clone(), result });
        assert_eq!(navigation.request(hit("", "new", "")), NavigationStatus::Pending);
        assert!(canceled.load(Ordering::Relaxed));
        tx.send(NavigationStatus::Located).unwrap();
        assert!(!navigation.tick(Path::new("unused.exe"), None));
        assert_eq!(navigation.status(), NavigationStatus::Pending);
        assert_eq!(navigation.pending.as_ref().unwrap().matched, "new");

        // Even a prior canceled job that has not yet returned cannot keep the
        // replacement pending after its original deadline.
        let (tx, result) = mpsc::sync_channel(1);
        navigation.active = Some(Job { canceled: canceled.clone(), result });
        navigation.requested_at = Some(Instant::now() - DEADLINE);
        assert!(navigation.tick(Path::new("unused.exe"), None));
        assert_eq!(navigation.status(), NavigationStatus::TimedOut);
        assert!(navigation.pending.is_none());
        tx.send(NavigationStatus::Located).unwrap();
        assert!(!navigation.tick(Path::new("unused.exe"), None));
        assert_eq!(navigation.status(), NavigationStatus::TimedOut);
        assert!(navigation.active.is_none());
    }
    #[test]
    fn hidden_surface_resets_layout_settling() {
        let mut navigation = NavigationController::default();
        navigation.request(hit("", "target", ""));
        navigation.requested_at = Some(Instant::now() - LAYOUT_SETTLE);
        // A freshly restored HWND must settle for a full interval even when
        // the request was queued before it became visible.
        let rect = RECT { left: 10, top: 20, right: 810, bottom: 620 };
        navigation.observe_anchor(Some((1,rect)));
        assert!(navigation.active.is_none());
        assert!(navigation.pending.is_some());
        assert!(navigation.visible_since.is_some());
        navigation.observe_anchor(None);
        assert!(navigation.visible_since.is_none());
        navigation.observe_anchor(Some((1,rect)));
        assert!(navigation.pending.is_some());
        assert!(navigation.active.is_none());
        // A same-HWND resize must also restart the settling interval.
        navigation.visible_since = Some((1,rect,Instant::now()-LAYOUT_SETTLE));
        navigation.observe_anchor(Some((1,RECT { top: 60, ..rect })));
        assert!(navigation.visible_since.unwrap().2.elapsed() < LAYOUT_SETTLE);
    }
    #[test]
    fn reject_non_body_result() {
        let mut item = hit("","target","");
        item.location = "Header · Paragraph 1".into();
        assert_eq!(verified_offset("target",&item),Err(NavigationStatus::NotAvailable));
    }
}
