use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub(crate) const REQUESTS: &str = "http.server.requests";
const START: &str = "process.start.time";
const UPTIME: &str = "process.uptime";

#[derive(Default)]
struct Timer {
    count: u64,
    sum: f64,
    max: f64,
}

#[derive(Eq, PartialEq, Ord, PartialOrd)]
struct Tags {
    method: String,
    status: String,
    uri: String,
}

impl Tags {
    fn pairs(&self) -> [(&str, &str); 5] {
        let outcome = match self.status.as_bytes().first() {
            Some(b'1') => "INFORMATIONAL",
            Some(b'2') => "SUCCESS",
            Some(b'3') => "REDIRECTION",
            Some(b'4') => "CLIENT_ERROR",
            Some(b'5') => "SERVER_ERROR",
            _ => "UNKNOWN",
        };
        [
            ("exception", "none"),
            ("method", &self.method),
            ("outcome", outcome),
            ("status", &self.status),
            ("uri", &self.uri),
        ]
    }
}

pub(crate) struct Registry {
    pub clock: Instant,
    pub wall: SystemTime,
    requests: BTreeMap<Tags, Timer>,
}

impl Registry {
    pub fn new() -> Self {
        Self {
            clock: Instant::now(),
            wall: SystemTime::now(),
            requests: BTreeMap::new(),
        }
    }

    pub fn observe(&mut self, method: &str, status: u16, uri: &str, elapsed: Duration) {
        const METHODS: &[&str] = &[
            "GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS", "TRACE", "CONNECT",
        ];
        let tags = Tags {
            method: if METHODS.contains(&method) {
                method
            } else {
                "UNKNOWN"
            }
            .into(),
            status: status.to_string(),
            uri: uri.into(),
        };
        // Bound memory even for applications that map many methods or status codes.
        if self.requests.len() >= 4096 && !self.requests.contains_key(&tags) {
            return;
        }
        let timer = self.requests.entry(tags).or_default();
        let seconds = elapsed.as_secs_f64();
        timer.count = timer.count.saturating_add(1);
        timer.sum += seconds;
        timer.max = timer.max.max(seconds);
    }

    pub fn names(&self) -> Value {
        let mut names = vec![START, UPTIME];
        if !self.requests.is_empty() {
            names.insert(0, REQUESTS);
        }
        json!({"names": names})
    }

    fn process(&self) -> [(&str, &str, f64); 2] {
        [
            (
                START,
                "Start time of the process since unix epoch",
                self.wall
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs_f64(),
            ),
            (
                UPTIME,
                "The uptime of the process",
                self.clock.elapsed().as_secs_f64(),
            ),
        ]
    }

    pub fn measure(&self, name: &str, filter: &[(&str, &str)]) -> Option<Value> {
        if let Some((_, description, value)) =
            self.process().into_iter().find(|(id, ..)| *id == name)
        {
            return filter.is_empty().then(|| json!({"name":name,"description":description,"baseUnit":"seconds","measurements":[{"statistic":"VALUE","value":value}],"availableTags":[]}));
        }
        if name != REQUESTS {
            return None;
        }
        let mut result = Timer::default();
        let mut available: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for (tags, timer) in &self.requests {
            let tags = tags.pairs();
            if !filter.iter().all(|tag| tags.contains(tag)) {
                continue;
            }
            result.count += timer.count;
            result.sum += timer.sum;
            result.max = result.max.max(timer.max);
            for (tag, value) in tags {
                if !filter.iter().any(|(key, _)| *key == tag) {
                    available.entry(tag).or_default().insert(value);
                }
            }
        }
        (result.count > 0).then(|| json!({"name":name,"baseUnit":"seconds","measurements":[
            {"statistic":"COUNT","value":result.count}, {"statistic":"TOTAL_TIME","value":result.sum}, {"statistic":"MAX","value":result.max}],
            "availableTags":available.iter().map(|(tag, values)| json!({"tag":tag,"values":values})).collect::<Vec<_>>() }))
    }

    pub fn scrape(&self) -> String {
        let mut text = String::new();
        for (name, description, value) in self.process() {
            let name = format!("{}_seconds", name.replace('.', "_"));
            let _ = writeln!(
                text,
                "# HELP {name} {description}\n# TYPE {name} gauge\n{name} {value}"
            );
        }
        if !self.requests.is_empty() {
            let base = "http_server_requests_seconds";
            let _ = writeln!(
                text,
                "# HELP {base} HTTP server request duration\n# TYPE {base} summary"
            );
            for (tags, timer) in &self.requests {
                let labels = labels(tags);
                let _ = writeln!(
                    text,
                    "{base}_count{{{labels}}} {}\n{base}_sum{{{labels}}} {}",
                    timer.count, timer.sum
                );
            }
            let _ = writeln!(
                text,
                "# HELP {base}_max Maximum HTTP server request duration\n# TYPE {base}_max gauge"
            );
            for (tags, timer) in &self.requests {
                let _ = writeln!(text, "{base}_max{{{}}} {}", labels(tags), timer.max);
            }
        }
        text
    }
}

fn labels(tags: &Tags) -> String {
    tags.pairs()
        .map(|(key, value)| {
            format!(
                "{key}=\"{}\"",
                value
                    .replace('\\', "\\\\")
                    .replace('"', "\\\"")
                    .replace('\n', "\\n")
            )
        })
        .join(",")
}
