//! How often terminal output and Agent presence are polled.
use super::*;

/// Uses the existing authenticated no-start Host Terminal list as a bounded
/// status-refresh fallback. Live Agents refresh every 3s, otherwise every 15s.
/// This does not create a new Host, Hook receiver or Terminal session.
pub fn agent_presence_refresh_due(tick: u64, sessions: &[TerminalSession]) -> bool {
    let active_agent = sessions
        .iter()
        .any(|session| session.running && session.agent_type.is_some());
    tick % if active_agent { 2 } else { 10 } == 1
}

/// Limits foreground read latency without polling the CLI at a high rate while
/// idle or hidden. The caller drives this with one lifecycle-bound 50ms timer.
#[derive(Debug, Clone)]
pub struct TerminalPollCadence {
    last_poll: Instant,
    interactive_until: Instant,
    echo_until: Instant,
    last_output_paint: Instant,
    /// When the oldest output that is not drawn yet was parsed.
    unpainted_since: Option<Instant>,
}

impl Default for TerminalPollCadence {
    fn default() -> Self {
        Self::new(Instant::now())
    }
}

impl TerminalPollCadence {
    pub const WAKE_INTERVAL: Duration = Duration::from_millis(50);
    /// Native Host push frames should be rendered on the next display frame,
    /// without spinning a 16ms timer when terminal is hidden or disconnected.
    const VISIBLE_STREAM_INTERVAL: Duration = Duration::from_millis(16);
    const FAST_INTERVAL: Duration = Duration::from_millis(100);
    const IDLE_INTERVAL: Duration = Duration::from_millis(350);
    const HIDDEN_INTERVAL: Duration = Duration::from_millis(1500);
    const ACTIVITY_WINDOW: Duration = Duration::from_secs(3);
    const ECHO_WINDOW: Duration = Duration::from_millis(250);
    const ECHO_INTERVAL: Duration = Duration::from_millis(8);
    /// Delay between two parse steps of output that is already here.
    pub const BACKLOG_INTERVAL: Duration = Duration::from_millis(4);
    const MAX_SYNCHRONIZED_WAIT: Duration = Duration::from_millis(150);

    pub fn wake_interval(stream_active: bool, terminal_visible: bool) -> Duration {
        if stream_active && terminal_visible {
            Self::VISIBLE_STREAM_INTERVAL
        } else {
            Self::WAKE_INTERVAL
        }
    }

    pub fn wake_interval_with_fps(stream_active:bool,terminal_visible:bool,fps:u64)->Duration{
        if !stream_active||!terminal_visible{return Self::WAKE_INTERVAL;}
        Duration::from_nanos(1_000_000_000u64.div_ceil(fps.clamp(5,120)))
    }

    /// Keep the configured frame cadence during input or output bursts, but
    /// avoid running a frame-rate UI callback for an idle terminal.
    pub fn workbench_wake_interval(
        &self,
        now: Instant,
        stream_active: bool,
        terminal_visible: bool,
        has_tabs: bool,
        fps: u64,
    ) -> Duration {
        if !has_tabs && !stream_active {
            return Duration::from_millis(150);
        }
        if !terminal_visible {
            return Duration::from_millis(100);
        }
        let interval = Self::wake_interval_with_fps(stream_active, true, fps);
        if now < self.interactive_until {
            interval
        } else {
            interval.max(Self::WAKE_INTERVAL)
        }
    }

    pub fn new(now: Instant) -> Self {
        Self {
            last_poll: now.checked_sub(Self::HIDDEN_INTERVAL).unwrap_or(now),
            interactive_until: now,
            echo_until: now,
            last_output_paint: now.checked_sub(Self::HIDDEN_INTERVAL).unwrap_or(now),
            unpainted_since: None,
        }
    }

    pub fn record_activity(&mut self, now: Instant) {
        self.interactive_until = now + Self::ACTIVITY_WINDOW;
    }

    /// Typed or pasted input. Its echo ignores the output frame rate.
    pub fn record_input(&mut self, now: Instant) {
        self.record_activity(now);
        self.echo_until = now + Self::ECHO_WINDOW;
    }

    pub fn record_visible_output(&mut self, now: Instant) {
        self.unpainted_since.get_or_insert(now);
    }

    pub fn record_paint(&mut self, now: Instant) {
        self.unpainted_since = None;
        self.last_output_paint = now;
    }

    /// Keep the last complete picture while a program is inside a screen
    /// update, but never hide output for longer than one such update may take.
    pub fn may_wait_for_screen_update(&self, now: Instant) -> bool {
        self.unpainted_since.is_some_and(|since| now.saturating_duration_since(since) < Self::MAX_SYNCHRONIZED_WAIT)
    }

    /// Time until parsed output may be drawn. Like Classic, the first output
    /// after a pause is drawn at once and only a sustained stream is paced.
    pub fn output_paint_wait(&self, now: Instant, fps: u64) -> Option<Duration> {
        self.unpainted_since.map(|_| {
            let interval = if now < self.echo_until { Self::ECHO_INTERVAL }
                else { Self::wake_interval_with_fps(true, true, fps) };
            interval.saturating_sub(now.saturating_duration_since(self.last_output_paint))
        })
    }

    pub fn is_due(&mut self, now: Instant, foreground: bool) -> bool {
        let interval = if !foreground {
            Self::HIDDEN_INTERVAL
        } else if now < self.interactive_until {
            Self::FAST_INTERVAL
        } else {
            Self::IDLE_INTERVAL
        };
        if now.saturating_duration_since(self.last_poll) < interval {
            return false;
        }
        self.last_poll = now;
        true
    }
}

#[cfg(test)]
mod terminal_poll_cadence_tests {
    use super::*;

    #[test]
    fn workbench_stream_wakes_back_off_when_idle_and_resume_on_activity() {
        let now = Instant::now();
        let mut cadence = TerminalPollCadence::new(now);
        assert_eq!(cadence.workbench_wake_interval(now, true, true, true, 120), Duration::from_millis(50));
        assert_eq!(cadence.workbench_wake_interval(now, true, true, true, 5), Duration::from_millis(200));
        assert_eq!(cadence.workbench_wake_interval(now, true, false, true, 120), Duration::from_millis(100));
        assert_eq!(cadence.workbench_wake_interval(now, false, false, false, 120), Duration::from_millis(150));
        assert_eq!(cadence.workbench_wake_interval(now, false, true, true, 120), Duration::from_millis(50));
        cadence.record_activity(now);
        assert_eq!(cadence.workbench_wake_interval(now, true, true, true, 120), Duration::from_nanos(8_333_334));
        assert_eq!(cadence.workbench_wake_interval(now + Duration::from_secs(3), true, true, true, 120), Duration::from_millis(50));
    }

    #[test]
    fn first_output_and_typed_echo_are_immediate_and_a_stream_is_paced() {
        let start = Instant::now();
        let ms = Duration::from_millis;
        let mut cadence = TerminalPollCadence::new(start);
        assert_eq!(cadence.output_paint_wait(start, 20), None);
        cadence.record_visible_output(start);
        assert_eq!(cadence.output_paint_wait(start, 20), Some(ms(0)));
        assert!(cadence.may_wait_for_screen_update(start + ms(149)));
        cadence.record_visible_output(start + ms(100));
        assert!(!cadence.may_wait_for_screen_update(start + ms(150)));
        cadence.record_paint(start);
        assert_eq!(cadence.output_paint_wait(start, 20), None);
        cadence.record_visible_output(start + ms(5));
        assert_eq!(cadence.output_paint_wait(start + ms(10), 20), Some(ms(40)));
        assert_eq!(cadence.output_paint_wait(start + ms(60), 20), Some(ms(0)));
        cadence.record_input(start + ms(10));
        assert_eq!(cadence.output_paint_wait(start + ms(10), 20), Some(ms(0)));
        cadence.record_paint(start + ms(255));
        cadence.record_visible_output(start + ms(260));
        assert_eq!(cadence.output_paint_wait(start + ms(265), 20), Some(ms(40)));
    }

    #[test]
    fn pushed_output_has_frame_rate_wakeup_only_in_visible_terminal() {
        assert_eq!(
            TerminalPollCadence::wake_interval(true, true),
            Duration::from_millis(16)
        );
        assert_eq!(
            TerminalPollCadence::wake_interval(true, false),
            TerminalPollCadence::WAKE_INTERVAL
        );
        assert_eq!(
            TerminalPollCadence::wake_interval(false, true),
            TerminalPollCadence::WAKE_INTERVAL
        );
    }

    #[test]
    fn configured_output_refresh_fps_changes_only_visible_stream_cadence(){
        assert_eq!(TerminalPollCadence::wake_interval_with_fps(true,true,5),Duration::from_millis(200));
        assert_eq!(TerminalPollCadence::wake_interval_with_fps(true,true,20),Duration::from_millis(50));
        assert_eq!(TerminalPollCadence::wake_interval_with_fps(true,true,120),Duration::from_nanos(8_333_334));
        assert_eq!(TerminalPollCadence::wake_interval_with_fps(true,false,120),TerminalPollCadence::WAKE_INTERVAL);
        assert_eq!(TerminalPollCadence::wake_interval_with_fps(false,true,5),TerminalPollCadence::WAKE_INTERVAL);
    }

    #[test]
    fn foreground_output_is_fast_only_during_activity_and_background_is_throttled() {
        let now = Instant::now();
        let mut cadence = TerminalPollCadence::new(now);
        assert!(cadence.is_due(now, true));
        assert!(!cadence.is_due(now + Duration::from_millis(99), true));
        cadence.record_activity(now + Duration::from_millis(100));
        assert!(cadence.is_due(now + Duration::from_millis(100), true));
        assert!(!cadence.is_due(now + Duration::from_millis(199), true));
        assert!(cadence.is_due(now + Duration::from_millis(200), true));
        assert!(!cadence.is_due(now + Duration::from_millis(400), false));
        assert!(cadence.is_due(now + Duration::from_millis(1700), false));
        assert!(!cadence.is_due(now + Duration::from_millis(1799), true));
        assert!(cadence.is_due(now + Duration::from_millis(1800), true));
        assert!(cadence.is_due(now + Duration::from_millis(3200), true));
        assert!(!cadence.is_due(now + Duration::from_millis(3449), true));
        assert!(cadence.is_due(now + Duration::from_millis(3550), true));
    }
}

/// Gate successive failed Host reads, independent of the normal polling
/// cadence, so a broken CLI cannot create an unbounded read loop.
#[derive(Debug, Clone)]
pub struct TerminalPollGate {
    enabled: bool,
    failures: u32,
    ticks_to_retry: u32,
}

impl Default for TerminalPollGate {
    fn default() -> Self {
        Self {
            enabled: true,
            failures: 0,
            ticks_to_retry: 0,
        }
    }
}

impl TerminalPollGate {
    pub fn enabled(&self) -> bool {
        self.enabled
    }
    pub fn toggle(&mut self) -> bool {
        self.enabled = !self.enabled;
        self.reset();
        self.enabled
    }
    pub fn tick(&mut self) -> bool {
        if !self.enabled {
            return false;
        }
        if self.ticks_to_retry > 0 {
            self.ticks_to_retry -= 1;
            return false;
        }
        true
    }
    pub fn reset(&mut self) {
        self.failures = 0;
        self.ticks_to_retry = 0;
    }
    pub fn failed(&mut self) {
        self.failures = self.failures.saturating_add(1);
        self.ticks_to_retry = 1u32 << self.failures.saturating_sub(1).min(4);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::test_fixtures::session;

    #[test]
    fn active_agent_status_polls_faster_without_spinning_when_host_is_idle() {
        let mut active = session("h1");
        active.agent_state = Some(AgentActivityState::Waiting);
        let mut stopped = active.clone();
        stopped.running = false;
        assert!(agent_presence_refresh_due(1, &[active.clone()]));
        assert!(!agent_presence_refresh_due(2, &[active.clone()]));
        assert!(agent_presence_refresh_due(3, &[active]));
        assert!(!agent_presence_refresh_due(3, &[stopped]));
        assert!(agent_presence_refresh_due(11, &[]));
        assert!(!agent_presence_refresh_due(12, &[]));
    }

    #[test]
    fn auto_poll_gate_backs_off_and_can_be_disabled_or_reset() {
        let mut gate = TerminalPollGate::default();
        assert!(gate.enabled());
        assert!(gate.tick());
        gate.failed();
        assert!(!gate.tick());
        assert!(gate.tick());
        gate.failed();
        assert!(!gate.tick());
        assert!(!gate.tick());
        assert!(gate.tick());
        for _ in 0..8 {
            gate.failed();
        }
        for _ in 0..16 {
            assert!(!gate.tick());
        }
        assert!(gate.tick());
        assert!(!gate.toggle());
        for _ in 0..20 {
            assert!(!gate.tick());
        }
        assert!(gate.toggle());
        assert!(gate.tick());
        gate.failed();
        gate.reset();
        assert!(gate.tick());
    }
}
