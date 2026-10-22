//! Similar supplies Unicode word boundaries and diff computation; Stet owns edits.
use serde_json::{Value, json};
use similar::{ChangeTag, TextDiff};

#[derive(Clone)]
pub struct Segment {
    pub original: String,
    pub corrected: String,
    pub changed: bool,
    pub restored: bool,
    /// Set when the user replaced the model's correction by hand. Display only:
    /// it never changes text() authority, which restored still owns.
    pub edited: bool,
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
                    edited: false,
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
                    "restored": segment.restored, "edited": segment.edited})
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
                segment.edited = true;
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

    fn changed_segment(snapshot: &Value, id: usize) -> &Value {
        snapshot
            .as_array()
            .unwrap()
            .iter()
            .find(|segment| segment["id"].as_u64() == Some(id as u64))
            .expect("a changed segment with that id")
    }

    #[test]
    fn manual_edits_are_flagged_apart_from_model_corrections() {
        let mut review = Review::new("teh package arrived", "the package arrived");
        let before = review.snapshot();
        let id = before
            .as_array()
            .unwrap()
            .iter()
            .find_map(|segment| segment["id"].as_u64())
            .unwrap() as usize;
        assert_eq!(changed_segment(&before, id)["edited"], false);

        review.change(id, Some("a".into())).unwrap();
        let after = review.snapshot();
        let segment = changed_segment(&after, id);
        assert_eq!(segment["edited"], true);
        assert_eq!(segment["restored"], false);
        assert_eq!(segment["original"], "teh");
        assert_eq!(segment["text"], "a");
        assert_eq!(review.text(), "a package arrived");
        // The flag is display metadata: the segment list and ids do not move.
        assert_eq!(
            after.as_array().unwrap().len(),
            before.as_array().unwrap().len()
        );
    }

    #[test]
    fn an_edit_is_harmless_after_restore_and_rearms_when_edited_again() {
        let mut review = Review::new("one two", "one three two");
        let id = review
            .snapshot()
            .as_array()
            .unwrap()
            .iter()
            .find_map(|segment| segment["id"].as_u64())
            .unwrap() as usize;
        review.change(id, Some("edited ".into())).unwrap();
        assert_eq!(review.text(), "one edited two");

        review.change(id, None).unwrap();
        let restored = review.snapshot();
        assert_eq!(changed_segment(&restored, id)["restored"], true);
        // Restoring an insertion publishes the original (empty) text again.
        assert_eq!(changed_segment(&restored, id)["text"], "");
        assert_eq!(review.text(), "one two");

        review.keep_all_original();
        assert_eq!(review.text(), "one two");
        assert_eq!(changed_segment(&review.snapshot(), id)["restored"], true);

        review.change(id, Some("again ".into())).unwrap();
        let again = review.snapshot();
        assert_eq!(changed_segment(&again, id)["edited"], true);
        assert_eq!(changed_segment(&again, id)["restored"], false);
        assert_eq!(review.text(), "one again two");
    }
}
