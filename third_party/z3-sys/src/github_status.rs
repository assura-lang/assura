/// GitHub release metadata and asset downloads return 403, 429, and 5xx
/// often enough to fail CI. Those statuses are worth another attempt.
/// 200 is success. 401 and 404 are not retryable.
pub fn retryable_github_status(code: u16) -> bool {
    code == 403 || code == 429 || (500..600).contains(&code)
}

/// Shared budget for the release-API and archive-download loops in `build.rs`.
pub const GH_ATTEMPTS: u32 = 4;

/// Connect and timeout errors retry until the last attempt.
pub fn retry_after_transport_error(attempt: u32) -> bool {
    attempt < GH_ATTEMPTS
}

/// HTTP retries use the same attempt budget and the same status set.
pub fn retry_after_http_status(attempt: u32, code: u16) -> bool {
    attempt < GH_ATTEMPTS && retryable_github_status(code)
}

/// Seconds to sleep before the next try: `2^attempt` (attempt 1 sleeps 2s).
pub fn backoff_secs(attempt: u32) -> u64 {
    2_u64.pow(attempt)
}

#[cfg(test)]
mod tests {
    use super::{
        GH_ATTEMPTS, backoff_secs, retry_after_http_status, retry_after_transport_error,
        retryable_github_status,
    };

    #[test]
    fn retries_rate_limit_and_server_errors() {
        for code in [403_u16, 429, 500, 502, 503, 504] {
            assert!(retryable_github_status(code), "{code}");
        }
    }

    #[test]
    fn does_not_retry_success_or_missing() {
        for code in [200_u16, 401, 404] {
            assert!(!retryable_github_status(code), "{code}");
        }
    }

    #[test]
    fn retries_transport_errors_before_last_attempt() {
        assert_eq!(GH_ATTEMPTS, 4);
        for attempt in 1..GH_ATTEMPTS {
            assert!(retry_after_transport_error(attempt), "{attempt}");
            assert_eq!(backoff_secs(attempt), 2_u64.pow(attempt));
        }
        assert!(!retry_after_transport_error(GH_ATTEMPTS));
    }

    #[test]
    fn retries_http_403_before_last_attempt() {
        for attempt in 1..GH_ATTEMPTS {
            assert!(retry_after_http_status(attempt, 403), "{attempt}");
        }
        assert!(!retry_after_http_status(GH_ATTEMPTS, 403));
    }

    #[test]
    fn retries_neither_http_404_nor_http_200() {
        for attempt in 1..=GH_ATTEMPTS {
            assert!(!retry_after_http_status(attempt, 404), "{attempt}");
            assert!(!retry_after_http_status(attempt, 200), "{attempt}");
        }
    }
}
