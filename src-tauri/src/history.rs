use crate::ocr::types::PostProcessMode;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryItem {
    pub id: String,
    pub text: String,
    pub mode: PostProcessMode,
    pub engine: String,
    pub languages: String,
    pub words: usize,
    pub duration_ms: u64,
    pub timestamp_ms: u64,
}

/// Privacy-first in-memory ring buffer for OCR history.
/// Never persisted to disk.
#[derive(Debug, Default)]
pub struct HistoryStore {
    items: VecDeque<HistoryItem>,
}

impl HistoryStore {
    pub fn push(&mut self, item: HistoryItem, limit: usize) {
        if limit == 0 {
            self.items.clear();
            return;
        }
        self.items.push_front(item);
        self.apply_limit(limit);
    }

    pub fn list(&self) -> Vec<HistoryItem> {
        self.items.iter().cloned().collect()
    }

    pub fn delete(&mut self, id: &str) -> bool {
        if let Some(pos) = self.items.iter().position(|item| item.id == id) {
            self.items.remove(pos);
            true
        } else {
            false
        }
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn apply_limit(&mut self, limit: usize) {
        while self.items.len() > limit {
            self.items.pop_back();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(id: &str) -> HistoryItem {
        HistoryItem {
            id: id.to_string(),
            text: format!("text-{id}"),
            mode: PostProcessMode::Auto,
            engine: "tesseract".to_string(),
            languages: "eng".to_string(),
            words: 1,
            duration_ms: 42,
            timestamp_ms: 1000,
        }
    }

    #[test]
    fn ring_buffer_caps_and_deletes_newest_first() {
        let mut store = HistoryStore::default();
        store.push(sample("1"), 2);
        store.push(sample("2"), 2);
        store.push(sample("3"), 2);

        let list = store.list();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, "3");
        assert_eq!(list[1].id, "2");

        assert!(store.delete("3"));
        assert!(!store.delete("missing"));
        assert_eq!(store.list().len(), 1);

        store.apply_limit(0);
        assert!(store.list().is_empty());
    }
}
