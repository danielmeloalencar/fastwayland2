//! Estatísticas puras do spike M0-10 (testáveis sem WPE).

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Summary {
    pub frames: u64,
    pub elapsed_ms: u64,
    pub fps: u64,
    pub p50_ms: u64,
    pub p95_ms: u64,
    pub rss_min_kb: u64,
    pub rss_max_kb: u64,
    pub rss_avg_kb: u64,
    pub rss_delta_kb: u64,
}

/// Lê `VmRSS:` de `/proc/self/status` (em KiB).
pub fn parse_vmrss(status: &str) -> Option<u64> {
    status.lines().find_map(|line| {
        line.strip_prefix("VmRSS:")
            .and_then(|value| value.split_whitespace().next())
            .and_then(|value| value.parse().ok())
    })
}

/// Extrai o PPID de uma linha de `/proc/<pid>/stat`: o `comm` entre parênteses
/// pode conter espaços, então o campo útil vem depois do último `)`.
pub fn parse_stat_ppid(stat: &str) -> Option<u32> {
    let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    fields.get(1)?.parse().ok()
}

/// Percentil por ranks (vizinho mais alto), suficiente para comparar spikes.
pub fn percentile(sorted: &[u64], percent: u32) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let rank = ((sorted.len() as u64 * u64::from(percent)).div_ceil(100)).max(1);
    let index = (rank - 1).min(sorted.len() as u64 - 1) as usize;
    sorted[index]
}

pub fn summarize(frame_ms: &[u64], rss_kb: &[u64]) -> Summary {
    let mut intervals: Vec<u64> = frame_ms
        .windows(2)
        .filter_map(|pair| pair[1].checked_sub(pair[0]))
        .filter(|delta| *delta > 0)
        .collect();
    intervals.sort_unstable();
    let elapsed_ms = frame_ms
        .first()
        .zip(frame_ms.last())
        .and_then(|(first, last)| last.checked_sub(*first))
        .unwrap_or(0);
    let frames = frame_ms.len() as u64;
    let fps = if elapsed_ms > 0 {
        frames.saturating_mul(1000) / elapsed_ms
    } else {
        0
    };
    let (rss_min_kb, rss_max_kb, rss_avg_kb) = if rss_kb.is_empty() {
        (0, 0, 0)
    } else {
        let min = *rss_kb.iter().min().unwrap_or(&0);
        let max = *rss_kb.iter().max().unwrap_or(&0);
        let sum: u64 = rss_kb.iter().sum();
        (min, max, sum / rss_kb.len() as u64)
    };
    Summary {
        frames,
        elapsed_ms,
        fps,
        p50_ms: percentile(&intervals, 50),
        p95_ms: percentile(&intervals, 95),
        rss_min_kb,
        rss_max_kb,
        rss_avg_kb,
        rss_delta_kb: rss_max_kb.saturating_sub(rss_min_kb),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vmrss() {
        let status = "Name:\twpe\nVmRSS:\t123456 kB\nVmSize:\t999 kB\n";
        assert_eq!(parse_vmrss(status), Some(123_456));
        assert_eq!(parse_vmrss("Name:\twpe\n"), None);
    }

    #[test]
    fn parses_ppid_after_comm() {
        assert_eq!(
            parse_stat_ppid("123 (wpe web process) R 42 99 99 0 -1 0\n"),
            Some(42)
        );
        assert_eq!(parse_stat_ppid("sem estatística"), None);
    }

    #[test]
    fn percentile_uses_nearest_rank() {
        assert_eq!(percentile(&[], 95), 0);
        assert_eq!(percentile(&[10, 20, 30, 40], 50), 20);
        assert_eq!(percentile(&[10, 20, 30, 40], 100), 40);
    }

    #[test]
    fn summarizes_frames_and_rss() {
        let frames = [0, 10, 30, 60, 100];
        let rss = [100, 120, 140];
        let summary = summarize(&frames, &rss);
        assert_eq!(summary.frames, 5);
        assert_eq!(summary.elapsed_ms, 100);
        assert_eq!(summary.fps, 50);
        assert_eq!(summary.p50_ms, 20);
        assert_eq!(summary.p95_ms, 40);
        assert_eq!(summary.rss_min_kb, 100);
        assert_eq!(summary.rss_max_kb, 140);
        assert_eq!(summary.rss_avg_kb, 120);
        assert_eq!(summary.rss_delta_kb, 40);
    }
}
