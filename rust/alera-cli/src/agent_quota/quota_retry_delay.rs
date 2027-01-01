/// How long a failed quota lookup waits before it is tried again.
pub(crate) fn quota_retry_delay(failures: u32) -> std::time::Duration {
    let minutes = 1_u64 << failures.clamp(1, 6);
    std::time::Duration::from_secs(minutes.min(60) * 60)
}
