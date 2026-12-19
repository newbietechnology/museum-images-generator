use museum_image_generator_lib::model::settings;
use museum_image_generator_lib::services::job_queue;
use museum_image_generator_lib::utils::concurrency::{
    MAX_CONCURRENT_JOBS, MIN_CONCURRENT_JOBS, clamp_concurrent_jobs, is_valid_concurrent_jobs,
};

#[test]
fn validates_supported_concurrent_job_bounds() {
    assert!(!is_valid_concurrent_jobs(0));
    for valid in MIN_CONCURRENT_JOBS..=MAX_CONCURRENT_JOBS {
        assert!(is_valid_concurrent_jobs(valid));
    }
    assert!(!is_valid_concurrent_jobs(MAX_CONCURRENT_JOBS + 1));
    assert!(!is_valid_concurrent_jobs(u8::MAX));
}

#[test]
fn clamps_requested_worker_counts_to_supported_bounds() {
    assert_eq!(clamp_concurrent_jobs(0), usize::from(MIN_CONCURRENT_JOBS));
    for valid in MIN_CONCURRENT_JOBS..=MAX_CONCURRENT_JOBS {
        let count = usize::from(valid);
        assert_eq!(clamp_concurrent_jobs(count), count);
    }
    assert_eq!(
        clamp_concurrent_jobs(usize::from(MAX_CONCURRENT_JOBS) + 1),
        usize::from(MAX_CONCURRENT_JOBS)
    );
    assert_eq!(
        clamp_concurrent_jobs(usize::MAX),
        usize::from(MAX_CONCURRENT_JOBS)
    );
}

#[test]
fn settings_and_job_queue_bounds_match_shared_utils() {
    assert_eq!(settings::MIN_CONCURRENT_JOBS, MIN_CONCURRENT_JOBS);
    assert_eq!(settings::MAX_CONCURRENT_JOBS, MAX_CONCURRENT_JOBS);
    assert_eq!(
        job_queue::MIN_CONCURRENT_JOBS,
        usize::from(MIN_CONCURRENT_JOBS)
    );
    assert_eq!(
        job_queue::MAX_CONCURRENT_JOBS,
        usize::from(MAX_CONCURRENT_JOBS)
    );
}
