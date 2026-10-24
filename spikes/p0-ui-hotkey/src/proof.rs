pub struct Fixture {
    original: String,
    changes: Vec<Change>,
}

#[derive(Clone)]
pub struct Change {
    pub id: usize,
    pub start: usize,
    pub end: usize,
    pub replacement: String,
    pub edit: Option<String>,
    pub restored: bool,
}

pub struct Proof {
    fixture: Fixture,
}

impl Fixture {
    pub fn small() -> Self {
        let (original, corrected) = include_str!("../fixtures/sample.txt")
            .trim_end_matches('\n')
            .split_once('\n')
            .expect("fixed fixture contains original and corrected lines");
        let first = original.find("recieved").unwrap();
        let second = original.find("café").unwrap();
        assert_eq!(corrected, "I received a note. مرحبا café!");
        Self {
            original: original.to_owned(),
            changes: vec![
                Change::new(1, first, first + "recieved".len(), "received"),
                Change::new(2, second, second + "café".len(), "café"),
            ],
        }
    }

    pub fn large() -> Self {
        let seed = "I recieved a note. مرحبا 🧑🏽‍💻 café! ";
        let seed_len = seed.chars().count();
        let mut original = seed.repeat(100_000 / seed_len);
        original.extend(std::iter::repeat_n(' ', 100_000 % seed_len));
        let first = original.find("recieved").unwrap();
        Self {
            original,
            changes: vec![Change::new(1, first, first + "recieved".len(), "received")],
        }
    }
}

impl Change {
    fn new(id: usize, start: usize, end: usize, replacement: &str) -> Self {
        Self {
            id,
            start,
            end,
            replacement: replacement.to_owned(),
            edit: None,
            restored: false,
        }
    }
}

impl Proof {
    pub fn new(fixture: Fixture) -> Self {
        Self { fixture }
    }

    pub fn original(&self) -> &str {
        &self.fixture.original
    }

    pub fn changes(&self) -> &[Change] {
        &self.fixture.changes
    }

    pub fn original_change(&self, id: usize) -> Option<&str> {
        let change = self.changes().iter().find(|change| change.id == id)?;
        Some(&self.original()[change.start..change.end])
    }

    pub fn edit(&mut self, id: usize, replacement: &str) -> Option<()> {
        let change = self
            .fixture
            .changes
            .iter_mut()
            .find(|change| change.id == id)?;
        change.edit = Some(replacement.to_owned());
        change.restored = false;
        Some(())
    }

    pub fn restore(&mut self, id: usize) -> Option<()> {
        let change = self
            .fixture
            .changes
            .iter_mut()
            .find(|change| change.id == id)?;
        change.restored = true;
        change.edit = None;
        Some(())
    }

    pub fn copy_change(&self, id: usize) -> Option<String> {
        let change = self.changes().iter().find(|change| change.id == id)?;
        Some(self.text_for(change).to_owned())
    }

    fn text_for<'a>(&'a self, change: &'a Change) -> &'a str {
        if change.restored {
            &self.original()[change.start..change.end]
        } else {
            change.edit.as_deref().unwrap_or(&change.replacement)
        }
    }

    pub fn render(&self) -> (String, Vec<(usize, usize, usize)>) {
        let mut output = String::with_capacity(self.original().len());
        let mut ranges = Vec::with_capacity(self.changes().len());
        let mut end = 0;
        for change in self.changes() {
            output.push_str(&self.original()[end..change.start]);
            let start = output.len();
            output.push_str(self.text_for(change));
            ranges.push((change.id, start, output.len()));
            end = change.end;
        }
        output.push_str(&self.original()[end..]);
        (output, ranges)
    }

    pub fn render_review(&self) -> (String, Vec<(usize, usize, usize, bool)>) {
        let mut output = String::with_capacity(self.original().len());
        let mut spans = Vec::with_capacity(self.changes().len() * 2);
        let mut end = 0;
        for change in self.changes() {
            output.push_str(&self.original()[end..change.start]);
            let start = output.len();
            output.push_str(&self.original()[change.start..change.end]);
            if change.restored {
                spans.push((change.id, start, output.len(), false));
            } else {
                spans.push((change.id, start, output.len(), true));
                output.push_str(" → ");
                let start = output.len();
                output.push_str(self.text_for(change));
                spans.push((change.id, start, output.len(), false));
            }
            end = change.end;
        }
        output.push_str(&self.original()[end..]);
        (output, spans)
    }

    pub fn copy_all(&self) -> String {
        self.render().0
    }
}
