//! Cooperative sampling of the translated servlet's actual native runtime threads.
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    thread::{self, ThreadId},
};

#[derive(Clone, Default)]
pub struct RuntimeThreads(Arc<Mutex<Threads>>);

#[derive(Default)]
struct Threads {
    next: u64,
    live: HashMap<ThreadId, ThreadSample>,
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadSample {
    pub thread_id: u64,
    pub thread_name: String,
    pub thread_state: &'static str,
    pub stack_trace: Vec<NativeFrame>,
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeFrame {
    pub function_name: String,
}

impl RuntimeThreads {
    pub(crate) fn state(&self, state: &'static str) {
        let current = thread::current();
        let Ok(mut data) = self.0.lock() else {
            return;
        };
        if let Some(sample) = data.live.get_mut(&current.id()) {
            sample.thread_state = state;
        } else {
            data.next += 1;
            let thread_id = data.next;
            data.live.insert(
                current.id(),
                ThreadSample {
                    thread_id,
                    thread_name: current.name().unwrap_or("unnamed").to_owned(),
                    thread_state: state,
                    stack_trace: Vec::new(),
                },
            );
        }
    }

    pub(crate) fn remove_current(&self) {
        if let Ok(mut data) = self.0.lock() {
            data.live.remove(&thread::current().id());
        }
    }

    pub fn capture(&self) -> Option<Vec<ThreadSample>> {
        let requesting = thread::current().id();
        let mut threads = self.0.lock().ok()?.live.clone();
        if let Some(current) = threads.get_mut(&requesting) {
            current.stack_trace = std::backtrace::Backtrace::force_capture()
                .to_string()
                .lines()
                .filter_map(|line| line.trim().split_once(": "))
                .filter(|(index, _)| index.bytes().all(|b| b.is_ascii_digit()))
                .map(|(_, name)| NativeFrame {
                    function_name: name.to_owned(),
                })
                .collect();
        }
        let mut samples: Vec<_> = threads.into_values().collect();
        samples.sort_by_key(|sample| sample.thread_id);
        Some(samples)
    }
}
