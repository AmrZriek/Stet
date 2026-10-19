//! Similar supplies Unicode word boundaries and diff computation; Stet owns edits.
use serde_json::{Value, json};
use similar::{ChangeTag, TextDiff};

#[derive(Clone)]
pub struct Segment {
    pub original: String,
    pub corrected: String,
    pub changed: bool,
    pub restored: bool,
}

#[derive(Clone)]
pub struct Review {
    segments: Vec<Segment>,
}

/// Provisional display only. The ungenerated tail remains ordinary source text,
/// and these segments deliberately have no change ids or mutation authority.
pub fn streaming_snapshot(original: &str, partial: &str) -> Value {
    let review = Review::new(original, partial);
    let last = review.segments.len().saturating_sub(1);
    Value::Array(review.segments.iter().enumerate().map(|(index, segment)| {
        if index == last && segment.changed && segment.corrected.is_empty() {
            json!({"text": segment.original, "pending": true})
        } else if segment.changed {
            json!({"text": segment.corrected, "original": segment.original, "changed": true})
        } else {
            json!({"text": segment.corrected})
        }
    }).collect())
}

impl Review {
    pub fn new(original: &str, corrected: &str) -> Self {
        let diff = TextDiff::configure().diff_unicode_words(original, corrected);
        let mut segments: Vec<Segment> = Vec::new();
        for change in diff.iter_all_changes() {
            let changed = change.tag() != ChangeTag::Equal;
            if segments
                .last()
                .is_none_or(|segment| segment.changed != changed)
            {
                segments.push(Segment {
                    original: String::new(),
                    corrected: String::new(),
                    changed,
                    restored: false,
                });
            }
            let segment = segments.last_mut().expect("one segment per diff group");
            match change.tag() {
                ChangeTag::Equal => {
                    segment.original.push_str(change.value());
                    segment.corrected.push_str(change.value());
                }
                ChangeTag::Delete => segment.original.push_str(change.value()),
                ChangeTag::Insert => segment.corrected.push_str(change.value()),
            }
        }
        Self { segments }
    }

    pub fn snapshot(&self) -> Value {
        Value::Array(
            self.segments
                .iter()
                .enumerate()
                .map(|(index, segment)| {
                    if segment.changed {
                        json!({"id": index + 1, "original": segment.original,
                    "text": if segment.restored { &segment.original } else { &segment.corrected },
                    "restored": segment.restored})
                    } else {
                        json!({"text": segment.corrected})
                    }
                })
                .collect(),
        )
    }

    pub fn text(&self) -> String {
        self.segments
            .iter()
            .map(|segment| {
                if segment.restored {
                    segment.original.as_str()
                } else {
                    segment.corrected.as_str()
                }
            })
            .collect()
    }

    pub fn change(&mut self, id: usize, replacement: Option<String>) -> Result<(), String> {
        let segment = id
            .checked_sub(1)
            .and_then(|index| self.segments.get_mut(index))
            .filter(|segment| segment.changed)
            .ok_or("Unknown change")?;
        match replacement {
            Some(text) => {
                segment.corrected = text;
                segment.restored = false;
            }
            None => segment.restored = true,
        }
        Ok(())
    }

    pub fn keep_all_original(&mut self) {
        for segment in &mut self.segments {
            if segment.changed {
                segment.restored = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn streaming_changes_are_visible_without_authority_and_the_tail_is_pending() {
        let snapshot = streaming_snapshot("teh package arrived. More follows.", "the package ");
        let segments = snapshot.as_array().unwrap();
        assert!(
            segments
                .iter()
                .any(|s| s["changed"] == true && s["original"] == "teh" && s["text"] == "the")
        );
        assert!(segments.iter().all(|s| s.get("id").is_none()));
        assert!(segments.last().unwrap()["pending"] == true);
        assert_eq!(segments.last().unwrap()["text"], "arrived. More follows.");
        let empty = streaming_snapshot("مرحبا café 🎯", "");
        assert_eq!(empty[0]["text"], "مرحبا café 🎯");
        assert_eq!(empty[0]["pending"], true);
    }
    #[test]
    fn arbitrary_diff_reconstructs_both_inputs_and_preserves_unicode() {
        let original = "I recieved a note. مرحبا café 🧑🏽‍💻!";
        let corrected = "I received a note. مرحبا café 🧑🏽‍💻!";
        let mut review = Review::new(original, corrected);
        assert_eq!(review.text(), corrected);
        let ids: Vec<_> = review
            .snapshot()
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|segment| segment["id"].as_u64())
            .collect();
        for id in ids {
            review.change(id as usize, None).unwrap();
        }
        assert_eq!(review.text(), original);
    }
    #[test]
    fn insertion_deletion_and_explicit_edits_are_exact() {
        let mut review = Review::new("one two", "one three two");
        assert_eq!(review.text(), "one three two");
        let id = review
            .snapshot()
            .as_array()
            .unwrap()
            .iter()
            .find_map(|segment| segment["id"].as_u64())
            .unwrap() as usize;
        review.change(id, Some("edited ".into())).unwrap();
        assert_eq!(review.text(), "one edited two");
        let deletion = Review::new("one three two", "one two");
        assert_eq!(deletion.text(), "one two");
        assert!(review.change(0, None).is_err());
    }

    #[test]
    fn keep_all_restores_insertions_deletions_and_edits_without_changing_ids() {
        let original = "teh first\r\nمرحبا café old ending";
        let mut review = Review::new(original, "the first\r\nمرحبا café new ending!");
        let before = review.snapshot();
        let ids = |snapshot: &Value| {
            snapshot
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|segment| segment["id"].as_u64())
                .collect::<Vec<_>>()
        };
        let original_ids = ids(&before);
        review
            .change(original_ids[0] as usize, Some("another edit".into()))
            .unwrap();
        review.keep_all_original();
        assert_eq!(review.text(), original);
        assert_eq!(ids(&review.snapshot()), original_ids);
        assert!(
            review
                .snapshot()
                .as_array()
                .unwrap()
                .iter()
                .filter(|segment| segment["id"].is_number())
                .all(|segment| segment["restored"] == true)
        );
    }
}
