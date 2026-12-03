use crate::model::{Download, Status};
use serde::Serialize;
use std::collections::{HashMap, VecDeque};

pub(crate) const PERIODS: [&str; 7] = ["1m", "5m", "30m", "3h", "6h", "12h", "24h"];
// Less than half of the 500 ms sampling tick, so a bucket never closes a tick early.
const FLUSH_TOLERANCE_MS: u64 = 100;
// Clients reveal samples with a playback delay of up to 1.5 s, so return enough
// history for the delayed left edge.
const PLAYBACK_HISTORY_MS: u64 = 2_000;
// A delayed tick is followed at once by the next one. A few milliseconds are too
// short to measure a rate: progress gathered while the service was busy would
// read as a huge peak. Count such bytes in the next regular measurement instead.
const MIN_RECORD_SPAN_MS: u64 = 250;

pub fn period(value: &str) -> Option<(u64, u64)> {
    match value {
        "realtime" => Some((30_000, 500)), // Compatibility with older clients.
        "1m" => Some((60_000, 500)),
        "5m" => Some((300_000, 500)),
        "30m" => Some((1_800_000, 1_000)),
        "3h" => Some((10_800_000, 5_000)),
        "6h" => Some((21_600_000, 10_000)),
        "12h" => Some((43_200_000, 20_000)),
        "24h" => Some((86_400_000, 40_000)),
        _ => None,
    }
}

#[derive(Clone, Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    pub start: u64,
    pub time: u64,
    pub bytes_per_second: Option<f64>,
    pub min_bytes_per_second: Option<f64>,
    pub max_bytes_per_second: Option<f64>,
}

impl Point {
    fn missing(time: u64) -> Self {
        Self {
            start: time,
            time,
            bytes_per_second: None,
            min_bytes_per_second: None,
            max_bytes_per_second: None,
        }
    }
    fn merge(&mut self, next: &Self) {
        let duration = self.time.saturating_sub(self.start) as f64;
        let next_duration = next.time.saturating_sub(next.start) as f64;
        self.bytes_per_second = self
            .bytes_per_second
            .zip(next.bytes_per_second)
            .map(|(a, b)| (a * duration + b * next_duration) / (duration + next_duration).max(1.0));
        self.min_bytes_per_second = self
            .min_bytes_per_second
            .zip(next.min_bytes_per_second)
            .map(|(a, b)| a.min(b));
        self.max_bytes_per_second = self
            .max_bytes_per_second
            .zip(next.max_bytes_per_second)
            .map(|(a, b)| a.max(b));
        self.time = next.time;
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub points: Vec<Point>,
    // The last output bucket is provisional and is replaced on the next read.
    pub cursor: u64,
    pub end: u64,
    pub active: bool,
    pub origin: u64,
}

struct Series {
    points: VecDeque<Point>,
    paused_points: VecDeque<Point>,
    origin: u64,
    start: u64,
    last: u64,
    bytes: u64,
    available: bool,
    min: f64,
    max: f64,
    interval: u64,
    window: u64,
    active: bool,
    paused_at: u64,
}

impl Series {
    fn new(now: u64, window: u64, interval: u64) -> Self {
        Self {
            points: VecDeque::from([Point::missing(now)]),
            paused_points: VecDeque::from([Point::missing(now)]),
            origin: now,
            start: now,
            last: now,
            bytes: 0,
            available: true,
            min: f64::INFINITY,
            max: 0.0,
            interval,
            window,
            active: false,
            paused_at: now,
        }
    }
    fn pending(&self) -> Point {
        let rate = self
            .available
            .then_some(1000.0 * self.bytes as f64 / (self.last - self.start).max(1) as f64);
        Point {
            start: self.start,
            time: self.last,
            bytes_per_second: rate,
            min_bytes_per_second: rate.map(|_| self.min),
            max_bytes_per_second: rate.map(|_| self.max),
        }
    }
    fn flush(&mut self) {
        if self.last == self.start {
            return;
        }
        self.points.push_back(self.pending());
        self.start = self.last;
        self.bytes = 0;
        self.available = true;
        self.min = f64::INFINITY;
        self.max = 0.0;
    }
    fn set_active(&mut self, active: bool) {
        if self.active == active {
            return;
        }
        if self.active && !active {
            self.paused_at = self.last;
            self.flush();
            self.paused_points.clone_from(&self.points);
        } else {
            self.paused_points.clear();
        }
        self.active = active;
    }
    fn record(&mut self, now: u64, bytes: u64, available: bool, active: bool) {
        if now <= self.last {
            return;
        }
        let rate = 1000.0 * bytes as f64 / (now - self.last) as f64;
        self.bytes += bytes;
        self.available &= available;
        self.min = self.min.min(rate);
        self.max = self.max.max(rate);
        self.last = now;
        self.set_active(active);
        // Sampling ticks arrive a few milliseconds early or late. Without slack,
        // a 499 ms tick leaves a provisional tail and then a double-length bucket.
        if now - self.start + FLUSH_TOLERANCE_MS >= self.interval {
            self.flush();
        }
        while self.points.len() > 2
            && self.points[1].time
                < now.saturating_sub(self.window + PLAYBACK_HISTORY_MS + self.interval)
        {
            self.points.pop_front();
        }
    }
    fn read(&self, since: Option<u64>, max_points: usize, include_idle: bool) -> Snapshot {
        let rolling = self.active || include_idle;
        let end = if rolling { self.last } else { self.paused_at };
        let start = end.saturating_sub(self.window + PLAYBACK_HISTORY_MS);
        let since = since.filter(|&time| time <= end);
        // Keep the stopped viewport independent of the rolling idle samples.
        let stored = if rolling {
            &self.points
        } else {
            &self.paused_points
        };
        let index = stored.iter().rposition(|p| p.time < start).unwrap_or(0);
        let max_points = max_points.clamp(64, 4096) as u64;
        let step = self.window.div_ceil(max_points).div_ceil(self.interval) * self.interval;
        let pending = (rolling && self.last > self.start).then(|| self.pending());
        let mut points: Vec<Point> = Vec::new();
        // Stored samples already have the requested resolution. Bucketing their
        // jittered start times again would merge random neighbours.
        let aggregate = step > self.interval;
        let mut key = None;
        for point in stored.iter().skip(index).chain(pending.iter()) {
            if point.time > end || since.is_some_and(|time| point.time <= time) {
                continue;
            }
            let bucket = point.start / step;
            // Keep the initial missing marker separate from measured buckets.
            if aggregate && key == Some(bucket) && point.start != point.time {
                points.last_mut().unwrap().merge(point);
            } else {
                points.push(point.clone());
            }
            key = (point.start != point.time).then_some(bucket);
        }
        let cursor = points
            .iter()
            .rev()
            .nth(1)
            .map_or(since.unwrap_or(0), |p| p.time);
        Snapshot {
            points,
            cursor,
            end,
            active: self.active,
            origin: self.origin,
        }
    }
}

pub struct Stats {
    last: u64,
    counters: HashMap<String, u64>,
    total_series: HashMap<&'static str, Series>,
    files: HashMap<String, Series>,
}
impl Stats {
    pub fn new(now: u64) -> Self {
        Self {
            last: now,
            counters: HashMap::new(),
            total_series: PERIODS
                .into_iter()
                .chain(["realtime"])
                .map(|p| {
                    let (w, i) = period(p).unwrap();
                    (p, Series::new(now, w, i))
                })
                .collect(),
            files: HashMap::new(),
        }
    }
    pub fn record(&mut self, now: u64, jobs: &[Download]) {
        if now < self.last + MIN_RECORD_SPAN_MS {
            return;
        }
        let available = now - self.last <= 1500;
        let busy = jobs.iter().any(|j| j.status == Status::Downloading);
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
                .or_insert_with(|| Series::new(self.last, 60_000, 500))
                .record(now, bytes, available, job.status == Status::Downloading);
        }
        for series in self.total_series.values_mut() {
            series.record(now, total, available, busy);
        }
        let ids: std::collections::HashSet<_> = jobs.iter().map(|j| &j.id).collect();
        self.files.retain(|id, _| ids.contains(id));
        self.counters.retain(|id, _| ids.contains(id));
        self.last = now;
    }
    // Commands change chart activity without advancing byte-counter measurements.
    pub fn update_activity(&mut self, jobs: &[Download]) {
        let busy = jobs.iter().any(|job| job.status == Status::Downloading);
        for series in self.total_series.values_mut() {
            series.set_active(busy);
        }
        for (id, series) in &mut self.files {
            series.set_active(
                jobs.iter()
                    .any(|job| job.id == *id && job.status == Status::Downloading),
            );
        }
    }
    pub fn total(
        &self,
        p: &str,
        since: Option<u64>,
        max_points: usize,
        include_idle: bool,
    ) -> Option<Snapshot> {
        self.total_series
            .get(p)
            .map(|s| s.read(since, max_points, include_idle))
    }
    pub fn files(&self, ids: &[String], since: Option<u64>) -> HashMap<String, Snapshot> {
        ids.iter()
            .filter_map(|id| {
                self.files
                    .get(id)
                    .map(|s| (id.clone(), s.read(since, 160, false)))
            })
            .collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn averages_extrema_and_live_partial_buckets_survive_aggregation() {
        let mut series = Series::new(0, 86_400_000, 40_000);
        series.record(500, 500, true, true);
        series.record(1000, 1500, true, true);
        let snapshot = series.read(None, 1000, false);
        let point = snapshot.points.last().unwrap();
        assert_eq!(point.bytes_per_second, Some(2000.0));
        assert_eq!(point.min_bytes_per_second, Some(1000.0));
        assert_eq!(point.max_bytes_per_second, Some(3000.0));
        assert_eq!(point.time, 1000);
        assert_eq!(snapshot.cursor, 0);
        series.record(1500, 0, true, true);
        assert_eq!(
            series
                .read(Some(snapshot.cursor), 1000, false)
                .points
                .last()
                .unwrap()
                .time,
            1500
        );
    }
    #[test]
    fn jittered_ticks_keep_regular_buckets_without_a_provisional_tail() {
        let mut series = Series::new(1000, 60_000, 500);
        let mut time = 1000;
        for (index, delta) in [499, 501, 498, 502, 499, 500, 501].into_iter().enumerate() {
            time += delta;
            series.record(time, 500, true, true);
            let snapshot = series.read(None, 160, false);
            assert_eq!(snapshot.points.len(), index + 2);
            assert_eq!(snapshot.points.last().unwrap().time, time);
            assert!(
                snapshot.points[1..]
                    .iter()
                    .all(|point| (498..=502).contains(&(point.time - point.start)))
            );
        }
    }
    #[test]
    fn pauses_freeze_the_window_but_active_zero_speed_keeps_running() {
        let mut series = Series::new(0, 60_000, 500);
        series.record(500, 0, true, true);
        assert!(series.read(None, 160, false).active);
        series.record(1000, 0, true, false);
        series.record(1500, 0, true, false);
        let paused = series.read(None, 160, false);
        assert!(!paused.active);
        assert_eq!(paused.end, 1000);
        assert_eq!(paused.points.last().unwrap().bytes_per_second, Some(0.0));
        series.record(2000, 500, true, true);
        assert_eq!(series.read(None, 160, false).end, 2000);
    }
    #[test]
    fn missing_intervals_are_not_zero_and_storage_is_bounded_for_a_day() {
        let mut series = Series::new(0, 86_400_000, 40_000);
        series.record(500, 500, true, true);
        series.record(5000, 500, false, true);
        assert_eq!(
            series
                .read(None, 1000, false)
                .points
                .last()
                .unwrap()
                .bytes_per_second,
            None
        );
        for time in (5500..90_000_000).step_by(500) {
            series.record(time, 500, true, true);
        }
        assert!(series.points.len() <= 2163);
        let full = series.read(None, 1000, false);
        assert!(full.points.len() <= 1003);
        let incremental = series.read(Some(full.cursor), 1000, false);
        assert_eq!(
            incremental.points.last().unwrap().time,
            full.points.last().unwrap().time
        );
        assert!(incremental.points.len() <= 2);
        assert!(Stats::new(0).total("24h", None, 1000, false).is_some());
    }

    #[test]
    fn incremental_replacement_matches_a_full_snapshot_across_bucket_boundaries() {
        let mut series = Series::new(1234, 300_000, 500);
        let mut client: Vec<Point> = Vec::new();
        let mut cursor = None;
        for time in (1734..100_000).step_by(500) {
            series.record(time, time % 7000, true, true);
            let delta = series.read(cursor, 64, false);
            if let Some(cursor) = cursor {
                client.retain(|p| p.time <= cursor);
            }
            client.extend(delta.points);
            cursor = Some(delta.cursor);
            assert_eq!(client, series.read(None, 64, false).points);
        }
    }

    #[test]
    fn activity_changes_preserve_the_measurement_clock_and_pending_tail() {
        let mut series = Series::new(0, 86_400_000, 40_000);
        series.record(500, 500, true, true);
        series.set_active(false);
        let paused = series.read(None, 1000, false);
        assert_eq!(paused.end, 500);
        assert_eq!(paused.points.last().unwrap().bytes_per_second, Some(1000.0));
        series.set_active(true);
        series.record(1000, 500, true, true);
        let resumed = series.read(None, 1000, false);
        assert_eq!(
            resumed.points.last().unwrap().max_bytes_per_second,
            Some(1000.0)
        );
        assert_eq!(
            resumed.points.last().unwrap().bytes_per_second,
            Some(1000.0)
        );
    }

    #[test]
    fn stopped_history_survives_idle_expiration_and_full_reload() {
        let mut series = Series::new(0, 60_000, 500);
        series.record(500, 500, true, true);
        series.record(1000, 1000, true, true);
        series.set_active(false);
        let frozen = series.read(None, 160, false);
        for time in (1500..=600_000).step_by(500) {
            series.record(time, 0, true, false);
        }
        let reloaded = series.read(None, 160, false);
        assert_eq!(reloaded.points, frozen.points);
        assert_eq!(reloaded.end, frozen.end);
        assert!(!reloaded.active);
        let live_idle = series.read(None, 160, true);
        assert_eq!(live_idle.end, 600_000);
        assert!(!live_idle.active);
        assert_eq!(live_idle.points.last().unwrap().bytes_per_second, Some(0.0));
        assert!(series.points.len() <= 127);
        assert!(series.paused_points.len() <= 127);

        series.record(600_500, 500, true, true);
        let resumed = series.read(None, 160, false);
        assert!(resumed.active);
        assert_eq!(resumed.end, 600_500);
        assert!(series.paused_points.is_empty());
        assert!(resumed.points.iter().all(|point| point.time > frozen.end));
    }

    #[test]
    fn bunched_ticks_wait_for_a_measurable_span() {
        let mut stats = Stats::new(1000);
        stats.record(1500, &[]);
        // A delayed tick fires again almost immediately.
        stats.record(1505, &[]);
        assert_eq!(stats.total("1m", None, 160, true).unwrap().end, 1500);
        stats.record(2000, &[]);
        let snapshot = stats.total("1m", None, 160, true).unwrap();
        assert_eq!(snapshot.end, 2000);
        assert_eq!(
            snapshot.points.last().unwrap().time - snapshot.points.last().unwrap().start,
            500
        );
    }
    #[test]
    fn rolling_idle_history_distinguishes_zero_speed_from_missing_measurements() {
        let mut stats = Stats::new(1000);
        stats.record(1500, &[]);
        let observed = stats.total("1m", None, 160, true).unwrap();
        assert_eq!(observed.end, 1500);
        assert_eq!(observed.points.last().unwrap().bytes_per_second, Some(0.0));

        stats.record(3500, &[]);
        let missing = stats.total("1m", Some(observed.cursor), 160, true).unwrap();
        assert_eq!(missing.end, 3500);
        assert_eq!(missing.points.last().unwrap().bytes_per_second, None);
        assert_eq!(stats.total("1m", None, 160, false).unwrap().end, 1000);
    }
}
