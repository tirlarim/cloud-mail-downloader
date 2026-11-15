use crate::model::Download;
use serde::Serialize;
use std::collections::{HashMap, VecDeque};

pub fn period(value: &str) -> Option<(u64, u64)> {
    match value {
        "realtime" => Some((30_000, 500)),
        "1m" => Some((60_000, 1000)),
        "5m" => Some((300_000, 2000)),
        "30m" => Some((1_800_000, 10_000)),
        _ => None,
    }
}
#[derive(Clone, Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    pub time: u64,
    pub bytes_per_second: Option<f64>,
}
struct Series {
    points: VecDeque<Point>,
    start: u64,
    bytes: u64,
    available: bool,
    interval: u64,
    window: u64,
}
impl Series {
    fn new(now: u64, window: u64, interval: u64) -> Self {
        Self {
            points: VecDeque::from([Point {
                time: now,
                bytes_per_second: None,
            }]),
            start: now,
            bytes: 0,
            available: true,
            interval,
            window,
        }
    }
    fn record(&mut self, now: u64, bytes: u64, available: bool, flush: bool) {
        self.bytes += bytes;
        self.available &= available;
        if now - self.start < self.interval && !flush {
            return;
        }
        if now == self.start {
            return;
        }
        self.points.push_back(Point {
            time: now,
            bytes_per_second: self
                .available
                .then_some(1000.0 * self.bytes as f64 / (now - self.start) as f64),
        });
        self.start = now;
        self.bytes = 0;
        self.available = true;
        while self.points.len() > 2
            && self.points[1].time < now.saturating_sub(self.window + self.interval)
        {
            self.points.pop_front();
        }
    }
    fn read(&self, now: u64, since: Option<u64>) -> Vec<Point> {
        let start = now.saturating_sub(self.window);
        let index = self
            .points
            .iter()
            .rposition(|p| p.time < start)
            .unwrap_or(0);
        self.points
            .iter()
            .skip(index)
            .filter(|p| since.is_none_or(|since| p.time > since))
            .cloned()
            .collect()
    }
}
pub struct Stats {
    last: u64,
    total: u64,
    counters: HashMap<String, u64>,
    busy: bool,
    total_series: HashMap<&'static str, Series>,
    files: HashMap<String, Series>,
}
impl Stats {
    pub fn new(now: u64) -> Self {
        Self {
            last: now,
            total: 0,
            counters: HashMap::new(),
            busy: false,
            total_series: ["realtime", "1m", "5m", "30m"]
                .into_iter()
                .map(|p| {
                    let (w, i) = period(p).unwrap();
                    (p, Series::new(now, w, i))
                })
                .collect(),
            files: HashMap::new(),
        }
    }
    pub fn record(&mut self, now: u64, jobs: &[Download]) {
        if now <= self.last {
            return;
        }
        let available = now - self.last <= 1500;
        let busy = jobs
            .iter()
            .any(|j| j.status == crate::model::Status::Downloading);
        let mut total = 0;
        for job in jobs {
            let before = self
                .counters
                .insert(job.id.clone(), job.session_bytes)
                .unwrap_or(0);
            let bytes = job.session_bytes.saturating_sub(before);
            total += bytes;
            self.files
                .entry(job.id.clone())
                .or_insert_with(|| Series::new(self.last, 60_000, 1000))
                .record(now, bytes, available, !busy && self.busy);
        }
        self.total += total;
        for series in self.total_series.values_mut() {
            series.record(now, total, available, !busy && self.busy);
        }
        let ids: std::collections::HashSet<_> = jobs.iter().map(|j| &j.id).collect();
        self.files.retain(|id, _| ids.contains(id));
        self.counters.retain(|id, _| ids.contains(id));
        self.last = now;
        self.busy = busy;
    }
    pub fn total(&self, p: &str, since: Option<u64>) -> Option<Vec<Point>> {
        self.total_series.get(p).map(|s| s.read(self.last, since))
    }
    pub fn files(&self, ids: &[String], since: Option<u64>) -> HashMap<String, Vec<Point>> {
        ids.iter()
            .filter_map(|id| {
                self.files
                    .get(id)
                    .map(|s| (id.clone(), s.read(self.last, since)))
            })
            .collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn observed_idle_is_zero_and_outages_are_missing() {
        let mut s = Stats::new(0);
        s.record(500, &[]);
        s.record(1000, &[]);
        assert_eq!(
            s.total("1m", None)
                .unwrap()
                .last()
                .unwrap()
                .bytes_per_second,
            Some(0.0)
        );
        s.record(5000, &[]);
        assert_eq!(
            s.total("1m", Some(1000))
                .unwrap()
                .last()
                .unwrap()
                .bytes_per_second,
            None
        );
        for t in (5500..2_000_000).step_by(500) {
            s.record(t, &[]);
        }
        assert!(s.total("realtime", None).unwrap().len() <= 63);
        assert!(s.total("30m", None).unwrap().len() <= 183);
    }
}
