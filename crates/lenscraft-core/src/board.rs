//! Visit board: the works a visitor wants to see, has seen, loves or wants to look up.
//!
//! Stored as JSON in the app data folder (`%LOCALAPPDATA%\lenscraft\visits.json`, or
//! `LENSCRAFT_HOME`). The CLI, the MCP tools and the app's kanban all change it through
//! these functions. A board file that cannot be read is an error, never silently replaced.
use crate::error::LensError;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Columns in board order: (id, title).
pub const BOARD_COLUMNS: [(&str, &str); 4] = [
    ("want", "Want to see"),
    ("seen", "Seen"),
    ("favourite", "Favourites"),
    ("lookup", "Look up later"),
];
const MAX_TITLE: usize = 300;
const MAX_NOTE: usize = 2000;
const MAX_CARDS: usize = 5000;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisitCard {
    pub id: String,
    pub column: String,
    pub title: String,
    #[serde(default)]
    pub creator: String,
    #[serde(default)]
    pub museum: String,
    /// Wikidata id when the work was grounded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qid: Option<String>,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub added_epoch: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisitBoard {
    #[serde(default = "one")]
    pub version: u32,
    #[serde(default)]
    pub cards: Vec<VisitCard>,
}

fn one() -> u32 {
    1
}

/// The app data folder: `LENSCRAFT_HOME`, else `%LOCALAPPDATA%\lenscraft`, else `.lenscraft`.
pub fn data_dir() -> PathBuf {
    if let Some(h) = std::env::var_os("LENSCRAFT_HOME").filter(|h| !h.is_empty()) {
        return PathBuf::from(h);
    }
    match std::env::var_os("LOCALAPPDATA").filter(|h| !h.is_empty()) {
        Some(base) => PathBuf::from(base).join("lenscraft"),
        None => PathBuf::from(".lenscraft"),
    }
}

pub fn default_board_path() -> PathBuf {
    data_dir().join("visits.json")
}

pub fn column_title(id: &str) -> Option<&'static str> {
    BOARD_COLUMNS
        .iter()
        .find(|(c, _)| *c == id)
        .map(|(_, t)| *t)
}

fn check_column(id: &str) -> Result<(), LensError> {
    match column_title(id) {
        Some(_) => Ok(()),
        None => Err(LensError::InvalidInput(format!(
            "unknown column '{id}'; use one of: {}",
            BOARD_COLUMNS
                .iter()
                .map(|(c, _)| *c)
                .collect::<Vec<_>>()
                .join(", ")
        ))),
    }
}

fn text(label: &str, raw: &str, max: usize, required: bool) -> Result<String, LensError> {
    let t: String = raw
        .chars()
        .map(|c| if c.is_control() && c != '\n' { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_string();
    if required && t.is_empty() {
        return Err(LensError::InvalidInput(format!(
            "{label} must not be empty"
        )));
    }
    if t.chars().count() > max {
        return Err(LensError::InvalidInput(format!(
            "{label} exceeds {max} characters"
        )));
    }
    Ok(t)
}

fn new_id() -> String {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("V-{millis}-{}", SEQ.fetch_add(1, Ordering::Relaxed))
}

fn now_epoch() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// What to put on the board.
#[derive(Debug, Clone, Default)]
pub struct NewVisit<'a> {
    pub column: &'a str,
    pub title: &'a str,
    pub creator: &'a str,
    pub museum: &'a str,
    pub qid: Option<&'a str>,
    pub note: &'a str,
}

impl VisitBoard {
    /// Load a board; a missing file is an empty board, an unreadable one an error.
    pub fn load(path: &Path) -> Result<Self, LensError> {
        match std::fs::read_to_string(path) {
            Ok(s) => serde_json::from_str(&s).map_err(|e| {
                LensError::Protocol(format!(
                    "visit board {} is not valid ({e}); fix or move the file, it is not overwritten",
                    path.display()
                ))
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(LensError::Io(format!("reading {}: {e}", path.display()))),
        }
    }

    /// Write via a temporary file and rename, so a crash never leaves half a board.
    pub fn save(&self, path: &Path) -> Result<(), LensError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| LensError::Io(format!("creating {}: {e}", dir.display())))?;
        }
        let body = serde_json::to_string_pretty(self)
            .map_err(|e| LensError::Protocol(format!("board serialize: {e}")))?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, body)
            .map_err(|e| LensError::Io(format!("writing {}: {e}", tmp.display())))?;
        std::fs::rename(&tmp, path)
            .map_err(|e| LensError::Io(format!("replacing {}: {e}", path.display())))
    }

    pub fn add(&mut self, v: &NewVisit<'_>) -> Result<VisitCard, LensError> {
        check_column(v.column)?;
        if self.cards.len() >= MAX_CARDS {
            return Err(LensError::InvalidInput(format!(
                "the board holds at most {MAX_CARDS} cards"
            )));
        }
        let title = text("title", v.title, MAX_TITLE, true)?;
        let qid = match v.qid.map(str::trim).filter(|q| !q.is_empty()) {
            None => None,
            Some(q)
                if q.starts_with('Q')
                    && q.len() > 1
                    && q[1..].chars().all(|c| c.is_ascii_digit()) =>
            {
                Some(q.to_string())
            }
            Some(q) => {
                return Err(LensError::InvalidInput(format!(
                    "qid must look like Q12418, got '{q}'"
                )))
            }
        };
        if let Some(q) = &qid {
            if let Some(dup) = self
                .cards
                .iter()
                .find(|c| c.qid.as_deref() == Some(q.as_str()))
            {
                return Err(LensError::InvalidInput(format!(
                    "'{}' ({q}) is already on the board in {}",
                    dup.title,
                    column_title(&dup.column).unwrap_or(&dup.column)
                )));
            }
        }
        let card = VisitCard {
            id: new_id(),
            column: v.column.to_string(),
            title,
            creator: text("creator", v.creator, MAX_TITLE, false)?,
            museum: text("museum", v.museum, MAX_TITLE, false)?,
            qid,
            note: text("note", v.note, MAX_NOTE, false)?,
            added_epoch: now_epoch(),
        };
        self.cards.push(card.clone());
        Ok(card)
    }

    /// Move a card to a column; `index` is its position among that column's cards.
    pub fn move_card(&mut self, id: &str, to: &str, index: Option<usize>) -> Result<(), LensError> {
        check_column(to)?;
        let pos = self
            .cards
            .iter()
            .position(|c| c.id == id)
            .ok_or_else(|| LensError::InvalidInput(format!("no card with id '{id}'")))?;
        let mut card = self.cards.remove(pos);
        card.column = to.to_string();
        let slots: Vec<usize> = self
            .cards
            .iter()
            .enumerate()
            .filter(|(_, c)| c.column == to)
            .map(|(i, _)| i)
            .collect();
        let at = match index {
            Some(i) if i < slots.len() => slots[i],
            _ => slots.last().map(|i| i + 1).unwrap_or(self.cards.len()),
        };
        self.cards.insert(at.min(self.cards.len()), card);
        Ok(())
    }

    pub fn set_note(&mut self, id: &str, note: &str) -> Result<(), LensError> {
        let note = text("note", note, MAX_NOTE, false)?;
        let card = self
            .cards
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or_else(|| LensError::InvalidInput(format!("no card with id '{id}'")))?;
        card.note = note;
        Ok(())
    }

    pub fn remove(&mut self, id: &str) -> Result<VisitCard, LensError> {
        let pos = self
            .cards
            .iter()
            .position(|c| c.id == id)
            .ok_or_else(|| LensError::InvalidInput(format!("no card with id '{id}'")))?;
        Ok(self.cards.remove(pos))
    }

    pub fn column(&self, id: &str) -> Vec<&VisitCard> {
        self.cards.iter().filter(|c| c.column == id).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visit<'a>(title: &'a str, qid: Option<&'a str>) -> NewVisit<'a> {
        NewVisit {
            column: "want",
            title,
            creator: "Pieter Bruegel the Elder",
            museum: "Kunsthistorisches Museum",
            qid,
            note: "",
        }
    }

    fn temp_path(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("lens-board-{tag}-{}.json", std::process::id()))
    }

    #[test]
    fn add_move_note_remove_roundtrip_through_a_file() -> Result<(), LensError> {
        let path = temp_path("rt");
        let _ = std::fs::remove_file(&path);
        let mut b = VisitBoard::load(&path)?;
        assert!(b.cards.is_empty(), "missing file is an empty board");
        let babel = b.add(&visit("The Tower of Babel", Some("Q15293656")))?;
        let hunters = b.add(&visit("The Hunters in the Snow", Some("Q500985")))?;
        b.move_card(&babel.id, "seen", None)?;
        b.move_card(&hunters.id, "seen", Some(0))?;
        assert_eq!(
            b.column("seen")
                .iter()
                .map(|c| c.title.as_str())
                .collect::<Vec<_>>(),
            vec!["The Hunters in the Snow", "The Tower of Babel"]
        );
        b.set_note(&babel.id, "Saal X, left wall")?;
        b.save(&path)?;
        let again = VisitBoard::load(&path)?;
        assert_eq!(again, b);
        let mut again = again;
        assert_eq!(again.remove(&hunters.id)?.title, "The Hunters in the Snow");
        assert_eq!(again.cards.len(), 1);
        let _ = std::fs::remove_file(&path);
        Ok(())
    }

    #[test]
    fn bad_input_is_refused_with_a_reason() -> Result<(), LensError> {
        let mut b = VisitBoard::default();
        assert_eq!(
            b.add(&visit("", None)).map(|_| ()).map_err(|e| e.kind()),
            Err("invalid")
        );
        assert_eq!(
            b.add(&NewVisit {
                column: "nope",
                ..visit("X", None)
            })
            .map(|_| ())
            .map_err(|e| e.kind()),
            Err("invalid")
        );
        assert!(b.add(&visit("X", Some("12418"))).is_err(), "qid without Q");
        b.add(&visit("Mona Lisa", Some("Q12418")))?;
        let dup = b.add(&visit("Mona Lisa again", Some("Q12418")));
        assert!(dup
            .map_err(|e| e.to_string())
            .err()
            .unwrap_or_default()
            .contains("already on the board"));
        assert!(b.move_card("no-such-id", "seen", None).is_err());
        assert!(b.move_card(&b.cards[0].id.clone(), "attic", None).is_err());
        Ok(())
    }

    #[test]
    fn a_corrupt_board_file_is_an_error_and_is_left_alone() -> Result<(), LensError> {
        let path = temp_path("corrupt");
        std::fs::write(&path, "{not json").map_err(|e| LensError::Io(e.to_string()))?;
        assert_eq!(
            VisitBoard::load(&path).map(|_| ()).map_err(|e| e.kind()),
            Err("protocol")
        );
        let still = std::fs::read_to_string(&path).map_err(|e| LensError::Io(e.to_string()))?;
        assert_eq!(still, "{not json");
        let _ = std::fs::remove_file(&path);
        Ok(())
    }
}
