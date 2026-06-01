use std::time::Instant;

pub struct Timer {
    label: String,
    start: Instant,
}

impl Timer {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            start: Instant::now(),
        }
    }

    pub fn elapsed_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    pub fn elapsed_us(&self) -> u64 {
        self.start.elapsed().as_micros() as u64
    }

    pub fn log_elapsed(&self) {
        let ms = self.elapsed_ms();
        if ms > 0 {
            log::info!(target: "aunic::perf", "[{}] elapsed: {}ms", self.label, ms);
        } else {
            log::info!(target: "aunic::perf", "[{}] elapsed: {}us", self.label, self.elapsed_us());
        }
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        self.log_elapsed();
    }
}

pub struct ScopeTimer {
    label: String,
    start: Instant,
    quiet: bool,
}

impl ScopeTimer {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            start: Instant::now(),
            quiet: false,
        }
    }

    pub fn quiet(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            start: Instant::now(),
            quiet: true,
        }
    }

    pub fn elapsed_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    pub fn log_and_reset(&mut self, phase: &str) {
        let ms = self.elapsed_ms();
        if !self.quiet {
            if ms > 0 {
                log::info!(target: "aunic::perf", "[{}::{}] elapsed: {}ms", self.label, phase, ms);
            } else {
                log::info!(target: "aunic::perf", "[{}::{}] elapsed: {}us", self.label, phase, self.elapsed_us());
            }
        }
        self.start = Instant::now();
    }

    fn elapsed_us(&self) -> u64 {
        self.start.elapsed().as_micros() as u64
    }
}

impl Drop for ScopeTimer {
    fn drop(&mut self) {
        if !self.quiet {
            let ms = self.elapsed_ms();
            if ms > 0 {
                log::info!(target: "aunic::perf", "[{}] total: {}ms", self.label, ms);
            } else {
                log::info!(target: "aunic::perf", "[{}] total: {}us", self.label, self.elapsed_us());
            }
        }
    }
}

pub fn format_bytes(bytes: usize) -> String {
    const KB: usize = 1024;
    const MB: usize = 1024 * KB;
    const GB: usize = 1024 * MB;

    if bytes >= GB {
        format!("{:.2}GB", bytes as f64 / GB as f64)
    } else if bytes >= MB {
        format!("{:.2}MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.2}KB", bytes as f64 / KB as f64)
    } else {
        format!("{}B", bytes)
    }
}

pub fn estimate_process_memory() -> usize {
    let status = std::fs::read_to_string("/proc/self/status").ok();
    status
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmRSS:"))
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|v| v.parse::<usize>().ok())
                .map(|kb| kb * 1024)
        })
        .unwrap_or(0)
}

pub fn log_memory(label: &str) {
    let mem = estimate_process_memory();
    if mem > 0 {
        log::info!(target: "aunic::perf", "[memory::{}] RSS: {}", label, format_bytes(mem));
    }
}
