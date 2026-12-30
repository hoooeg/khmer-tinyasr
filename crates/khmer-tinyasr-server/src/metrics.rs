use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};

/// Lightweight lock-free Prometheus metrics for Khmer TinyASR.
#[derive(Default)]
pub struct ServerMetrics {
    pub transcribe_requests: AtomicU64,
    pub detect_requests: AtomicU64,
    pub error_requests: AtomicU64,
    pub active_jobs: AtomicI64,
    pub queued_jobs: AtomicI64,
    pub active_ws_sessions: AtomicI64,
    pub audio_ms_total: AtomicU64,
    pub inference_ms_total: AtomicU64,
}

impl ServerMetrics {
    pub fn record_transcription(&self, duration_sec: f64, inference_sec: f64) {
        self.transcribe_requests.fetch_add(1, Ordering::Relaxed);
        self.audio_ms_total
            .fetch_add((duration_sec.max(0.0) * 1000.0).round() as u64, Ordering::Relaxed);
        self.inference_ms_total
            .fetch_add((inference_sec.max(0.0) * 1000.0).round() as u64, Ordering::Relaxed);
    }

    pub fn record_detect(&self) {
        self.detect_requests.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_error(&self) {
        self.error_requests.fetch_add(1, Ordering::Relaxed);
    }

    pub fn render_prometheus(
        &self,
        max_concurrent: usize,
        max_ws_sessions: usize,
        threads: usize,
    ) -> String {
        let transcribe = self.transcribe_requests.load(Ordering::Relaxed);
        let detect = self.detect_requests.load(Ordering::Relaxed);
        let errors = self.error_requests.load(Ordering::Relaxed);
        let active = self.active_jobs.load(Ordering::Relaxed).max(0);
        let queued = self.queued_jobs.load(Ordering::Relaxed).max(0);
        let ws = self.active_ws_sessions.load(Ordering::Relaxed).max(0);
        let audio_sec = self.audio_ms_total.load(Ordering::Relaxed) as f64 / 1000.0;
        let infer_sec = self.inference_ms_total.load(Ordering::Relaxed) as f64 / 1000.0;

        format!(
            "# HELP khmer_tinyasr_transcribe_requests_total Total completed transcription requests\n\
             # TYPE khmer_tinyasr_transcribe_requests_total counter\n\
             khmer_tinyasr_transcribe_requests_total {transcribe}\n\
             # HELP khmer_tinyasr_detect_requests_total Total completed language detection requests\n\
             # TYPE khmer_tinyasr_detect_requests_total counter\n\
             khmer_tinyasr_detect_requests_total {detect}\n\
             # HELP khmer_tinyasr_errors_total Total failed API requests\n\
             # TYPE khmer_tinyasr_errors_total counter\n\
             khmer_tinyasr_errors_total {errors}\n\
             # HELP khmer_tinyasr_active_jobs Currently executing inference jobs\n\
             # TYPE khmer_tinyasr_active_jobs gauge\n\
             khmer_tinyasr_active_jobs {active}\n\
             # HELP khmer_tinyasr_queued_jobs Requests waiting for a concurrency slot\n\
             # TYPE khmer_tinyasr_queued_jobs gauge\n\
             khmer_tinyasr_queued_jobs {queued}\n\
             # HELP khmer_tinyasr_active_ws_sessions Active real-time WebSocket streaming sessions\n\
             # TYPE khmer_tinyasr_active_ws_sessions gauge\n\
             khmer_tinyasr_active_ws_sessions {ws}\n\
             # HELP khmer_tinyasr_audio_seconds_total Cumulative audio duration transcribed in seconds\n\
             # TYPE khmer_tinyasr_audio_seconds_total counter\n\
             khmer_tinyasr_audio_seconds_total {audio_sec:.3}\n\
             # HELP khmer_tinyasr_inference_seconds_total Cumulative CPU inference time in seconds\n\
             # TYPE khmer_tinyasr_inference_seconds_total counter\n\
             khmer_tinyasr_inference_seconds_total {infer_sec:.3}\n\
             # HELP khmer_tinyasr_max_concurrent Configured maximum concurrent inference jobs\n\
             # TYPE khmer_tinyasr_max_concurrent gauge\n\
             khmer_tinyasr_max_concurrent {max_concurrent}\n\
             # HELP khmer_tinyasr_max_ws_sessions Configured maximum concurrent WebSocket sessions\n\
             # TYPE khmer_tinyasr_max_ws_sessions gauge\n\
             khmer_tinyasr_max_ws_sessions {max_ws_sessions}\n\
             # HELP khmer_tinyasr_threads Configured CPU threads per inference engine\n\
             # TYPE khmer_tinyasr_threads gauge\n\
             khmer_tinyasr_threads {threads}\n"
        )
    }
}

/// RAII drop guard that increments an AtomicI64 on creation and decrements it on drop.
pub struct GaugeGuard<'a> {
    counter: &'a AtomicI64,
}

impl<'a> GaugeGuard<'a> {
    pub fn enter(counter: &'a AtomicI64) -> Self {
        counter.fetch_add(1, Ordering::Relaxed);
        Self { counter }
    }
}

impl Drop for GaugeGuard<'_> {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::Relaxed);
    }
}
