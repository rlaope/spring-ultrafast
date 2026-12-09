//! OpenJDK forward/backward word DFA, with its dictionary subdivision.
use std::collections::HashSet;

use super::{before, code_point};

pub(super) struct WordRules {
    pub(super) categories: &'static [(u32, i8)],
    pub(super) columns: usize,
    pub(super) forward: &'static [usize],
    pub(super) backward: &'static [usize],
    pub(super) accept: &'static [bool],
    pub(super) lookahead: &'static [bool],
    pub(super) dictionary: Option<Dictionary>,
}

pub(super) struct Dictionary {
    pub(super) uses_category: &'static [bool],
    pub(super) columns: &'static [(u32, u8)],
    pub(super) edges: &'static [&'static [(u8, i16)]],
}

const DONE: u32 = 0xffff;

pub(super) struct Boundaries<'a> {
    text: &'a [u16],
    rule: &'a WordRules,
    at: usize,
    last: Option<usize>,
    cache: Vec<usize>,
    cache_index: usize,
}

impl WordRules {
    pub(super) fn boundaries<'a>(&'a self, text: &'a [u16]) -> Boundaries<'a> {
        Boundaries {
            text,
            rule: self,
            at: 0,
            last: None,
            cache: Vec::new(),
            cache_index: 0,
        }
    }

    fn category(&self, cp: u32) -> Option<usize> {
        let result =
            self.categories[self.categories.partition_point(|&(start, _)| start <= cp) - 1].1;
        usize::try_from(result).ok()
    }
}

impl Boundaries<'_> {
    pub(super) fn is_boundary(&mut self, index: usize) -> bool {
        index == 0 || self.following(index - 1) == Some(index)
    }

    fn current(&self) -> u32 {
        if self.at < self.text.len() {
            code_point(self.text, self.at).0
        } else {
            DONE
        }
    }

    fn next_index(&self) -> usize {
        if self.at < self.text.len() {
            self.at + code_point(self.text, self.at).1
        } else {
            self.at
        }
    }

    fn step_forward(&mut self) -> u32 {
        let next = self.next_index();
        // CharacterIterator's next-code-point helper leaves the cursor where
        // it is when the *next* step would be at the end.
        if next == self.text.len() {
            return DONE;
        }
        self.at = next;
        self.current()
    }

    fn step_back(&mut self) -> u32 {
        if self.at == 0 {
            return DONE;
        }
        let (cp, at) = before(self.text, self.at);
        self.at = at;
        cp
    }

    fn following(&mut self, index: usize) -> Option<usize> {
        if self
            .cache
            .first()
            .zip(self.cache.last())
            .is_some_and(|(&start, &end)| start <= index && index < end)
        {
            self.cache_index = self.cache.partition_point(|&pos| pos <= index);
            self.at = self.cache[self.cache_index];
            return Some(self.at);
        }
        self.cache.clear();
        self.at = index;
        if index == 0 {
            self.last = self.next_boundary();
            return self.last;
        }
        if let Some(last) = self.last.filter(|&last| last < index) {
            self.at = last;
        } else {
            self.seek_safe_start();
        }
        let mut result = Some(self.at);
        while result.is_some_and(|at| at <= index) {
            result = self.next_boundary();
        }
        self.last = result;
        result
    }

    fn seek_safe_start(&mut self) {
        let mut state = 1;
        let mut last = Some(0);
        let mut cp = self.current();
        while cp != DONE && state != 0 {
            let category = self.rule.category(cp);
            if let Some(category) = category {
                state = self.rule.backward[state * self.rule.columns + category];
            }
            cp = self.step_back();
            if state == 0 || cp == DONE {
                break;
            }
            last = category;
        }
        if cp != DONE {
            if last.is_some() {
                self.step_forward();
            }
            self.step_forward();
        }
    }

    fn next_boundary(&mut self) -> Option<usize> {
        if self.cache_index + 1 < self.cache.len() {
            self.cache_index += 1;
            self.at = self.cache[self.cache_index];
            return Some(self.at);
        }
        self.cache.clear();
        if self.at == self.text.len() {
            return None;
        }
        let start = self.at;
        let mut end = self.next_index();
        let mut saved = 0;
        let mut state = 1;
        let mut cp = self.current();
        let mut dict_hits = 0;
        while cp != DONE && state != 0 {
            if let Some(category) = self.rule.category(cp) {
                state = self.rule.forward[state * self.rule.columns + category];
                if self
                    .rule
                    .dictionary
                    .as_ref()
                    .is_some_and(|d| d.uses_category[category])
                {
                    dict_hits += 1;
                }
            }
            match (self.rule.lookahead[state], self.rule.accept[state]) {
                (true, true) => end = saved,
                (true, false) => saved = self.next_index(),
                (false, true) => end = self.next_index(),
                (false, false) => (),
            }
            cp = self.step_forward();
        }
        if cp == DONE && saved == self.text.len() {
            end = saved;
        }
        self.at = end;
        if dict_hits > 1
            && end > start + 1
            && let Some(dictionary) = &self.rule.dictionary
        {
            self.cache = self.subdivide(dictionary, start, end);
            self.cache_index = 1;
            self.at = self.cache[1];
        }
        Some(self.at)
    }

    fn subdivide(&mut self, dictionary: &Dictionary, start: usize, end: usize) -> Vec<usize> {
        self.at = start;
        while !self
            .rule
            .category(self.current())
            .is_some_and(|category| dictionary.uses_category[category])
        {
            if self.step_forward() == DONE {
                return vec![start, end];
            }
        }
        let mut chosen = Vec::new();
        let mut alternatives = Vec::new();
        let mut rejected = HashSet::new();
        let mut farthest = self.at;
        let mut longest = None;
        let mut state = 0;
        let mut cp = self.current();
        loop {
            if dictionary.transition(state, 0) == -1 {
                alternatives.push(self.at);
            }
            let next = dictionary.transition(state, dictionary.column(cp));
            if next == -1 {
                chosen.push(self.at);
                break;
            }
            state = next as usize;
            if state != 0 && self.at < end {
                cp = self.step_forward();
                continue;
            }
            if self.at > farthest {
                farthest = self.at;
                longest = Some(chosen.clone());
            }
            while alternatives.last().is_some_and(|i| rejected.contains(i)) {
                alternatives.pop();
            }
            if let Some(split) = alternatives.pop() {
                while chosen.last().is_some_and(|&at| split < at) {
                    if let Some(at) = chosen.pop() {
                        rejected.insert(at);
                    }
                }
                chosen.push(split);
                self.at = split;
            } else if let Some(best) = &longest {
                chosen.clone_from(best);
                if farthest >= end {
                    break;
                }
                self.at = farthest + 1;
            } else {
                if self.at != start && chosen.last() != Some(&self.at) {
                    chosen.push(self.at);
                }
                let previous = self.at;
                self.step_forward();
                chosen.push(self.at);
                if self.at == previous {
                    break;
                }
            }
            if self.at >= end {
                break;
            }
            cp = self.current();
        }
        chosen.pop();
        chosen.insert(0, start);
        chosen.push(end);
        chosen
    }
}

impl Dictionary {
    fn column(&self, cp: u32) -> u8 {
        self.columns[self.columns.partition_point(|&(start, _)| start <= cp) - 1].1
    }

    fn transition(&self, state: usize, column: u8) -> i16 {
        let row = self.edges[state];
        row.binary_search_by_key(&column, |&(col, _)| col)
            .map_or(0, |i| row[i].1)
    }
}
