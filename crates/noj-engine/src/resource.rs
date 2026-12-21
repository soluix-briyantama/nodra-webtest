//! Host resource probing and safe parallel worker capping (E09).
use noj_core::{HostResources, LoginRateLimit, ResourceProbe};

/// Estimated RAM per concurrent Chromium browser process (MB).
pub const RAM_MB_PER_BROWSER: u64 = 400;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerCap {
    pub requested: u32,
    pub effective: u32,
    pub capped_reason: Option<String>,
}

/// Computes the safe effective worker count from host CPU/RAM and optional login rate limit.
pub fn compute_worker_cap(
    requested: Option<u32>,
    res: HostResources,
    rate_limit: Option<&LoginRateLimit>,
) -> WorkerCap {
    let cpu_cap = res.cpu_cores.max(1);
    let ram_cap =
        u32::try_from((res.available_ram_mb / RAM_MB_PER_BROWSER).max(1)).unwrap_or(u32::MAX);
    let rate_cap = rate_limit.map(|r| r.max_logins.max(1));

    let mut max_safe = cpu_cap.min(ram_cap);
    if let Some(rc) = rate_cap {
        max_safe = max_safe.min(rc);
    }
    max_safe = max_safe.clamp(1, 64);

    let req = requested.unwrap_or(max_safe).clamp(1, 64);
    if req <= max_safe {
        return WorkerCap {
            requested: req,
            effective: req,
            capped_reason: None,
        };
    }

    let mut reasons = Vec::new();
    if ram_cap < req {
        reasons.push(format!(
            "available RAM ({} MB ≈ {} browser workers @ {} MB each)",
            res.available_ram_mb, ram_cap, RAM_MB_PER_BROWSER
        ));
    }
    if cpu_cap < req {
        reasons.push(format!("CPU cores ({cpu_cap})"));
    }
    if let Some(rc) = rate_cap {
        if rc < req {
            reasons.push(format!("environment loginRateLimit ({rc})"));
        }
    }
    let reason = format!(
        "Requested {req} workers capped to {max_safe} due to {}",
        reasons.join(", ")
    );
    WorkerCap {
        requested: req,
        effective: max_safe,
        capped_reason: Some(reason),
    }
}

/// OS resource probe using stdlib + lightweight OS memory query (no `unsafe`, no extra crates).
pub struct SysResourceProbe;

impl ResourceProbe for SysResourceProbe {
    fn probe(&self) -> HostResources {
        let cpu_cores = std::thread::available_parallelism()
            .map(|n| u32::try_from(n.get()).unwrap_or(4))
            .unwrap_or(2);
        let available_ram_mb = probe_available_ram_mb().unwrap_or(4096);
        HostResources {
            cpu_cores,
            available_ram_mb,
        }
    }
}

fn probe_available_ram_mb() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/proc/meminfo").ok()?;
        for key in ["MemAvailable:", "MemFree:"] {
            if let Some(line) = text.lines().find(|l| l.starts_with(key)) {
                let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
                return Some(kb / 1024);
            }
        }
        None
    }
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("sysctl")
            .args(["-n", "hw.memsize"])
            .output()
            .ok()?;
        let bytes: u64 = String::from_utf8_lossy(&out.stdout).trim().parse().ok()?;
        Some((bytes / (1024 * 1024)) / 2)
    }
    #[cfg(target_os = "windows")]
    {
        // ponytail: once-per-suite PowerShell query avoids unsafe Win32 FFI or extra crates; swap for GlobalMemoryStatusEx if probe ever runs on a hot path.
        let out = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "[math]::Floor((Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory / 1024)",
            ])
            .output()
            .ok()?;
        String::from_utf8_lossy(&out.stdout).trim().parse().ok()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_by_ram_and_rate_limit() {
        let cap = compute_worker_cap(
            Some(6),
            HostResources {
                cpu_cores: 8,
                available_ram_mb: 900,
            },
            None,
        );
        assert_eq!(cap.effective, 2);
        assert!(cap.capped_reason.as_deref().unwrap().contains("RAM"));

        let cap2 = compute_worker_cap(
            Some(8),
            HostResources {
                cpu_cores: 8,
                available_ram_mb: 16_000,
            },
            Some(&LoginRateLimit {
                max_logins: 3,
                window_seconds: 60,
            }),
        );
        assert_eq!(cap2.effective, 3);
        assert!(cap2
            .capped_reason
            .as_deref()
            .unwrap()
            .contains("loginRateLimit"));
    }
}
