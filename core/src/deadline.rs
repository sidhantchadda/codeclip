use crate::config::DeadlineConfig;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct RunDeadline {
    started_at: Instant,
    hard_deadline: Option<Instant>,
    synthesis_reserve: Duration,
    story_reserve: Duration,
    scene_plan_reserve: Duration,
    tts_reserve: Duration,
    shutdown_buffer: Duration,
}

impl RunDeadline {
    pub fn new(config: &DeadlineConfig) -> Self {
        let started_at = Instant::now();
        Self {
            started_at,
            hard_deadline: config
                .target_wall_time_seconds
                .and_then(|seconds| started_at.checked_add(Duration::from_secs(seconds))),
            synthesis_reserve: Duration::from_secs(config.synthesis_reserve_seconds),
            story_reserve: Duration::from_secs(config.story_reserve_seconds),
            scene_plan_reserve: Duration::from_secs(config.scene_plan_reserve_seconds),
            tts_reserve: Duration::from_secs(config.tts_reserve_seconds),
            shutdown_buffer: Duration::from_secs(config.shutdown_buffer_seconds),
        }
    }

    pub fn elapsed(&self) -> Duration {
        self.started_at.elapsed()
    }

    pub fn remaining(&self) -> Duration {
        self.hard_deadline
            .map(|deadline| deadline.saturating_duration_since(Instant::now()))
            .unwrap_or(Duration::MAX)
    }

    pub fn exploration_remaining(&self) -> Duration {
        self.remaining().saturating_sub(
            self.synthesis_reserve
                + self.story_reserve
                + self.scene_plan_reserve
                + self.tts_reserve
                + self.shutdown_buffer,
        )
    }

    pub fn synthesis_remaining(&self) -> Duration {
        self.remaining().saturating_sub(
            self.story_reserve + self.scene_plan_reserve + self.tts_reserve + self.shutdown_buffer,
        )
    }

    pub fn story_remaining(&self) -> Duration {
        self.remaining()
            .saturating_sub(self.scene_plan_reserve + self.tts_reserve + self.shutdown_buffer)
    }

    pub fn scene_remaining(&self) -> Duration {
        self.remaining().saturating_sub(self.shutdown_buffer)
    }

    pub fn tts_remaining(&self) -> Duration {
        self.remaining().saturating_sub(self.shutdown_buffer)
    }

    pub fn tts_before_scene_remaining(&self) -> Duration {
        self.remaining()
            .saturating_sub(self.scene_plan_reserve + self.shutdown_buffer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn upstream_reserves_time_for_one_story_stage() {
        let config = DeadlineConfig {
            target_wall_time_seconds: Some(300),
            ..DeadlineConfig::default()
        };
        let deadline = RunDeadline::new(&config);
        let remaining = deadline.remaining();
        let exploration = deadline.exploration_remaining();
        let synthesis = deadline.synthesis_remaining();
        let story = deadline.story_remaining();
        for (actual, reserve) in [(exploration, 150), (synthesis, 120), (story, 60)] {
            let expected = remaining.saturating_sub(Duration::from_secs(reserve));
            assert!(actual <= expected);
            assert!(expected - actual < Duration::from_secs(1));
        }
    }
}
