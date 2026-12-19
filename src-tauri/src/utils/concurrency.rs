//! Pure, stateless concurrency bound constants and helpers shared across settings and job queue.

/// Minimum allowed concurrent background jobs across the application.
pub const MIN_CONCURRENT_JOBS: u8 = 1;

/// Maximum allowed concurrent background jobs across the application.
pub const MAX_CONCURRENT_JOBS: u8 = 4;

/// Returns `true` if `value` lies within the supported concurrent job bounds (`1..=4`).
pub fn is_valid_concurrent_jobs(value: u8) -> bool {
    (MIN_CONCURRENT_JOBS..=MAX_CONCURRENT_JOBS).contains(&value)
}

/// Clamps a requested worker count into the supported concurrent job bounds (`1..=4`).
pub fn clamp_concurrent_jobs(value: usize) -> usize {
    value.clamp(
        usize::from(MIN_CONCURRENT_JOBS),
        usize::from(MAX_CONCURRENT_JOBS),
    )
}
