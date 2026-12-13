//! Timestamps are data. The runtime never reads a host clock.
use core::time::Duration;

#[cfg(feature = "std")]
pub type DefaultEventTime = std::time::SystemTime;
#[cfg(not(feature = "std"))]
pub type DefaultEventTime = Duration;

/// One ordered clock domain per observation window. Hosts may supply relative
/// durations directly. Reset or unwrap hardware counters before ingestion.
pub trait EventTime: Copy + Ord {
    /// Fallback at the start of a window whose lower bound underflows.
    const ORIGIN: Self;
    fn checked_earlier(self, span: Duration) -> Option<Self>;
    fn checked_later(self, span: Duration) -> Option<Self>;
    /// Elapsed time, zero for reversed instants. Paths are checked for
    /// ordering before sampling; a future event is never overdue.
    fn saturating_elapsed(self, earlier: Self) -> Duration;
}

impl EventTime for Duration {
    const ORIGIN: Self = Duration::ZERO;

    fn checked_earlier(self, span: Duration) -> Option<Self> {
        self.checked_sub(span)
    }

    fn checked_later(self, span: Duration) -> Option<Self> {
        self.checked_add(span)
    }

    fn saturating_elapsed(self, earlier: Self) -> Duration {
        self.saturating_sub(earlier)
    }
}

#[cfg(feature = "std")]
impl EventTime for std::time::SystemTime {
    const ORIGIN: Self = Self::UNIX_EPOCH;

    fn checked_earlier(self, span: Duration) -> Option<Self> {
        self.checked_sub(span)
    }

    fn checked_later(self, span: Duration) -> Option<Self> {
        self.checked_add(span)
    }

    fn saturating_elapsed(self, earlier: Self) -> Duration {
        self.duration_since(earlier).unwrap_or_default()
    }
}
