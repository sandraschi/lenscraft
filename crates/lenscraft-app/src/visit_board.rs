//! Visit board window: the shared craft-biz-ui kanban over lenscraft-core's `VisitBoard`.
//!
//! The board widget never changes data; its events go through the same `VisitBoard`
//! functions the CLI (`lenscraft-mcp board ...`) and the MCP tools (`lens_board_*`) use.
use craft_biz_ui::kanban::{Board, Card, Column, Event};
use craft_biz_ui::Tone;
use egui::{Context, RichText};
use lenscraft_core::{column_title, default_board_path, NewVisit, VisitBoard, BOARD_COLUMNS};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

const UNDO_DEPTH: usize = 30;
const SYNC_POLL_INTERVAL: Duration = Duration::from_secs(2);

fn file_mtime(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok().and_then(|m| m.modified().ok())
}

/// Fields of the "add a work" form.
#[derive(Debug, Clone, Default)]
pub struct AddDraft {
    pub column: String,
    pub title: String,
    pub creator: String,
    pub museum: String,
    pub qid: String,
    pub note: String,
}

pub struct BoardUi {
    pub open: bool,
    pub board: VisitBoard,
    path: PathBuf,
    /// The board file could not be read; nothing is saved until it is fixed, so a
    /// damaged file is never overwritten with an empty board.
    pub load_error: Option<String>,
    selected: Option<String>,
    undo: Vec<VisitBoard>,
    add: Option<AddDraft>,
    note_draft: String,
    last_mtime: Option<SystemTime>,
    last_check: Instant,
}

fn tone(column: &str) -> Tone {
    match column {
        "want" => Tone::Info,
        "seen" => Tone::Ok,
        "favourite" => Tone::Accent,
        "lookup" => Tone::Warn,
        _ => Tone::Neutral,
    }
}

impl BoardUi {
    pub fn load() -> Self {
        let path = default_board_path();
        let last_mtime = file_mtime(&path);
        let (board, load_error) = match VisitBoard::load(&path) {
            Ok(b) => (b, None),
            Err(e) => (VisitBoard::default(), Some(e.to_string())),
        };
        Self {
            open: false,
            board,
            path,
            load_error,
            selected: None,
            undo: Vec::new(),
            add: None,
            note_draft: String::new(),
            last_mtime,
            last_check: Instant::now(),
        }
    }

    /// A board at a given path (tests, other data folders).
    #[cfg(test)]
    pub fn from_parts(board: VisitBoard, path: PathBuf, load_error: Option<String>) -> Self {
        let last_mtime = file_mtime(&path);
        Self {
            open: true,
            board,
            path,
            load_error,
            selected: None,
            undo: Vec::new(),
            add: None,
            note_draft: String::new(),
            last_mtime,
            last_check: Instant::now(),
        }
    }

    /// Reload `visits.json` if it was modified externally (e.g. from the iPhone PWA or CLI).
    pub fn reload_if_changed(&mut self, force: bool) -> Option<String> {
        let mtime = file_mtime(&self.path);
        if !force && mtime == self.last_mtime {
            return None;
        }
        self.last_mtime = mtime;
        match VisitBoard::load(&self.path) {
            Ok(fresh) => {
                self.board = fresh;
                self.load_error = None;
                if let Some(sel) = &self.selected {
                    if let Some(c) = self.board.cards.iter().find(|c| &c.id == sel) {
                        self.note_draft = c.note.clone();
                    } else {
                        self.selected = None;
                        self.note_draft.clear();
                    }
                }
                Some("Visit board synced from disk.".to_string())
            }
            Err(e) => {
                self.load_error = Some(e.to_string());
                Some(format!("Board reload failed: {e}"))
            }
        }
    }

    fn save(&mut self) -> Result<(), String> {
        if let Some(e) = &self.load_error {
            return Err(format!("not saved, the board file could not be read: {e}"));
        }
        self.board.save(&self.path).map_err(|e| e.to_string())?;
        self.last_mtime = file_mtime(&self.path);
        Ok(())
    }

    fn snapshot(&mut self) {
        self.undo.push(self.board.clone());
        if self.undo.len() > UNDO_DEPTH {
            self.undo.remove(0);
        }
    }

    /// Change the board, save, and undo the change in memory if it could not be saved.
    fn commit(&mut self, change: impl FnOnce(&mut VisitBoard) -> Result<String, String>) -> String {
        if let Some(e) = &self.load_error {
            return format!("Board is read-only: {e}");
        }
        // Pull any external iPhone/CLI writes before mutating so we never clobber them.
        let _ = self.reload_if_changed(false);
        if let Some(e) = &self.load_error {
            return format!("Board is read-only: {e}");
        }
        self.snapshot();
        match change(&mut self.board) {
            Ok(msg) => match self.save() {
                Ok(()) => msg,
                Err(e) => {
                    if let Some(prev) = self.undo.pop() {
                        self.board = prev;
                    }
                    e
                }
            },
            Err(e) => {
                self.undo.pop();
                e
            }
        }
    }

    /// Put a work on the board from elsewhere in the app. Returns a status line.
    pub fn add_visit(&mut self, v: &NewVisit<'_>) -> String {
        self.commit(|b| {
            b.add(v)
                .map(|c| {
                    format!(
                        "Added '{}' to {}.",
                        c.title,
                        column_title(&c.column).unwrap_or(&c.column)
                    )
                })
                .map_err(|e| e.to_string())
        })
    }

    /// Open the board with the add form filled in.
    pub fn prefill_add(&mut self, draft: AddDraft) {
        self.add = Some(draft);
        self.open = true;
    }

    fn cards(&self) -> Vec<Card> {
        self.board
            .cards
            .iter()
            .map(|c| {
                let mut meta = Vec::new();
                if !c.creator.is_empty() {
                    meta.push(c.creator.clone());
                }
                if !c.note.is_empty() {
                    meta.push("note".to_string());
                }
                Card {
                    id: c.id.clone(),
                    column: c.column.clone(),
                    lane: String::new(),
                    key: c.qid.clone().unwrap_or_default(),
                    title: c.title.clone(),
                    tags: if c.museum.is_empty() {
                        Vec::new()
                    } else {
                        vec![(c.museum.clone(), Tone::Neutral)]
                    },
                    accent: tone(&c.column),
                    badge: None,
                    assignee: None,
                    meta,
                    blocked: None,
                    done: false,
                }
            })
            .collect()
    }

    /// Draw the window. Returns a status line when something happened.
    pub fn show(&mut self, ctx: &Context) -> Option<String> {
        if !self.open {
            return None;
        }
        let mut status = None;
        if self.last_check.elapsed() >= SYNC_POLL_INTERVAL {
            self.last_check = Instant::now();
            if let Some(msg) = self.reload_if_changed(false) {
                status = Some(msg);
            }
        }
        ctx.request_repaint_after(SYNC_POLL_INTERVAL);
        let mut open = self.open;
        egui::Window::new("Visit Board")
            .open(&mut open)
            .default_size([1040.0, 600.0])
            .resizable(true)
            .show(ctx, |ui| {
                if let Some(e) = &self.load_error {
                    let red = if ui.visuals().dark_mode {
                        egui::Color32::from_rgb(248, 113, 113)
                    } else {
                        egui::Color32::from_rgb(185, 28, 28)
                    };
                    ui.colored_label(red, format!("Read-only: {e}"));
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Add a work...").clicked() {
                        self.add = Some(AddDraft {
                            column: "want".to_string(),
                            ..AddDraft::default()
                        });
                    }
                    if ui
                        .add_enabled(!self.undo.is_empty(), egui::Button::new("Undo"))
                        .clicked()
                    {
                        if let Some(prev) = self.undo.pop() {
                            self.board = prev;
                            status = Some(match self.save() {
                                Ok(()) => "Undone.".to_string(),
                                Err(e) => e,
                            });
                        }
                    }
                    if ui.button("Refresh").clicked() {
                        status = self.reload_if_changed(true);
                    }
                    for (id, title) in BOARD_COLUMNS {
                        ui.weak(format!("{title}: {}", self.board.column(id).len()));
                    }
                    ui.weak(self.path.display().to_string());
                });
                if let Some(msg) = self.add_form(ui) {
                    status = Some(msg);
                }
                // The selected card sits above the board: the board scrolls and takes all
                // remaining height, so anything drawn after it ends up outside the window.
                if let Some(msg) = self.detail(ui) {
                    status = Some(msg);
                }
                ui.separator();
                let columns: Vec<Column> = BOARD_COLUMNS
                    .iter()
                    .map(|(id, title)| Column::new(*id, *title, tone(id)))
                    .collect();
                let cards = self.cards();
                let events = Board::new("lens_visits", &columns, &cards)
                    .selected(self.selected.as_deref())
                    .show(ui);
                for ev in events {
                    if let Some(msg) = self.handle(ev) {
                        status = Some(msg);
                    }
                }
            });
        self.open = open;
        status
    }

    fn handle(&mut self, ev: Event) -> Option<String> {
        match ev {
            Event::Moved {
                card, to, index, ..
            } => Some(self.commit(|b| {
                b.move_card(&card, &to, Some(index))
                    .map(|()| format!("Moved to {}.", column_title(&to).unwrap_or(&to)))
                    .map_err(|e| e.to_string())
            })),
            Event::Refused { reason, .. } => Some(reason),
            Event::Select(id) => {
                self.select(id);
                None
            }
            Event::Open(id) => {
                self.select(id);
                None
            }
            Event::Add { column, .. } => {
                self.add = Some(AddDraft {
                    column,
                    ..AddDraft::default()
                });
                None
            }
            Event::Undo => {
                let prev = self.undo.pop()?;
                self.board = prev;
                Some(match self.save() {
                    Ok(()) => "Undone.".to_string(),
                    Err(e) => e,
                })
            }
        }
    }

    fn select(&mut self, id: String) {
        self.note_draft = self
            .board
            .cards
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.note.clone())
            .unwrap_or_default();
        self.selected = Some(id);
    }

    fn add_form(&mut self, ui: &mut egui::Ui) -> Option<String> {
        let mut submit = false;
        let mut cancel = false;
        {
            let d = self.add.as_mut()?;
            ui.group(|ui| {
                ui.label(RichText::new("Add a work").strong());
                egui::Grid::new("visit_add_grid")
                    .num_columns(2)
                    .show(ui, |ui| {
                        let col_label = ui.label("Column");
                        egui::ComboBox::from_id_salt("visit_add_col")
                            .selected_text(column_title(&d.column).unwrap_or("Want to see"))
                            .show_ui(ui, |ui| {
                                for (id, title) in BOARD_COLUMNS {
                                    ui.selectable_value(&mut d.column, id.to_string(), title);
                                }
                            })
                            .response
                            .labelled_by(col_label.id);
                        ui.end_row();
                        for (label, field) in [
                            ("Title", &mut d.title),
                            ("Creator", &mut d.creator),
                            ("Museum", &mut d.museum),
                            ("Wikidata id", &mut d.qid),
                            ("Note", &mut d.note),
                        ] {
                            let l = ui.label(label);
                            ui.text_edit_singleline(field).labelled_by(l.id);
                            ui.end_row();
                        }
                    });
                ui.horizontal(|ui| {
                    submit = ui.button("Add").clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
        }
        if cancel {
            self.add = None;
            return None;
        }
        if !submit {
            return None;
        }
        let d = self.add.clone().unwrap_or_default();
        let before = self.board.cards.len();
        let msg = self.add_visit(&NewVisit {
            column: &d.column,
            title: &d.title,
            creator: &d.creator,
            museum: &d.museum,
            qid: Some(d.qid.as_str()).filter(|q| !q.trim().is_empty()),
            note: &d.note,
        });
        if self.board.cards.len() > before {
            self.add = None;
        }
        Some(msg)
    }

    fn detail(&mut self, ui: &mut egui::Ui) -> Option<String> {
        let id = self.selected.clone()?;
        let card = self.board.cards.iter().find(|c| c.id == id)?.clone();
        let mut status = None;
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&card.title).strong());
            if !card.creator.is_empty() {
                ui.label(format!("by {}", card.creator));
            }
            if !card.museum.is_empty() {
                ui.label(format!("at {}", card.museum));
            }
            if let Some(q) = &card.qid {
                ui.hyperlink_to(q, format!("https://www.wikidata.org/wiki/{q}"));
            }
        });
        ui.horizontal(|ui| {
            let l = ui.label("Note:");
            ui.text_edit_singleline(&mut self.note_draft)
                .labelled_by(l.id);
            if ui.button("Save note").clicked() {
                let note = self.note_draft.clone();
                status = Some(self.commit(|b| {
                    b.set_note(&id, &note)
                        .map(|()| "Note saved.".to_string())
                        .map_err(|e| e.to_string())
                }));
            }
            if ui.button("Remove card").clicked() {
                status = Some(self.commit(|b| {
                    b.remove(&id)
                        .map(|c| format!("Removed '{}'.", c.title))
                        .map_err(|e| e.to_string())
                }));
                self.selected = None;
            }
        });
        status
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft_biz_ui::kanban;
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    fn board_with(titles: &[(&str, &str)]) -> VisitBoard {
        let mut b = VisitBoard::default();
        for (title, column) in titles {
            let _ = b.add(&NewVisit {
                column,
                title,
                creator: "Pieter Bruegel the Elder",
                museum: "Kunsthistorisches Museum",
                qid: None,
                note: "",
            });
        }
        b
    }

    fn temp(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("lens-app-board-{tag}-{}.json", std::process::id()))
    }

    #[test]
    fn the_window_draws_real_cards_and_opens_the_add_form() {
        let board = board_with(&[
            ("The Tower of Babel", "want"),
            ("The Hunters in the Snow", "seen"),
        ]);
        let ids: Vec<String> = board.cards.iter().map(|c| c.id.clone()).collect();
        let ui_state = BoardUi::from_parts(board, temp("draw"), None);
        let mut fonts_ready = false;
        let mut h = Harness::builder()
            .with_size([1200.0, 760.0])
            .build_ui_state(
                move |ui, st: &mut BoardUi| {
                    if !fonts_ready {
                        craft_biz_ui::theme::install_fonts(ui.ctx());
                        fonts_ready = true;
                        return;
                    }
                    st.show(ui.ctx());
                },
                ui_state,
            );
        h.run();
        for id in &ids {
            assert!(
                kanban::card_rect(&h.ctx, "lens_visits", id).is_some(),
                "card {id} not drawn"
            );
        }
        h.get_by_label("Add a work...").click();
        h.run();
        assert!(h.query_by_label("Add").is_some(), "add form did not open");
    }

    #[test]
    fn a_move_is_saved_and_can_be_undone() {
        let path = temp("move");
        let _ = std::fs::remove_file(&path);
        let board = board_with(&[("The Tower of Babel", "want")]);
        let id = board
            .cards
            .first()
            .map(|c| c.id.clone())
            .unwrap_or_default();
        let mut ui_state = BoardUi::from_parts(board, path.clone(), None);
        let msg = ui_state.handle(Event::Moved {
            card: id.clone(),
            from: "want".to_string(),
            to: "favourite".to_string(),
            from_lane: String::new(),
            to_lane: String::new(),
            index: 0,
        });
        assert_eq!(msg.as_deref(), Some("Moved to Favourites."));
        let saved = VisitBoard::load(&path).unwrap_or_default();
        assert_eq!(
            saved.cards.first().map(|c| c.column.as_str()),
            Some("favourite")
        );
        ui_state.handle(Event::Undo);
        let undone = VisitBoard::load(&path).unwrap_or_default();
        assert_eq!(
            undone.cards.first().map(|c| c.column.as_str()),
            Some("want")
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_board_that_could_not_be_read_is_never_overwritten() {
        let path = temp("readonly");
        let _ = std::fs::write(&path, "{damaged");
        let mut ui_state = BoardUi::from_parts(
            VisitBoard::default(),
            path.clone(),
            Some("damaged".to_string()),
        );
        let msg = ui_state.add_visit(&NewVisit {
            column: "want",
            title: "Anything",
            ..NewVisit::default()
        });
        assert!(msg.contains("read-only"), "{msg}");
        assert_eq!(
            std::fs::read_to_string(&path).unwrap_or_default(),
            "{damaged"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn external_file_change_is_reloaded_without_losing_new_cards() {
        let path = temp("extsync");
        let _ = std::fs::remove_file(&path);
        let mut initial = VisitBoard::default();
        let _ = initial.add(&NewVisit {
            column: "want",
            title: "The Tower of Babel",
            ..NewVisit::default()
        });
        let _ = initial.save(&path);

        let mut ui_state = BoardUi::from_parts(initial, path.clone(), None);
        assert_eq!(ui_state.board.cards.len(), 1);

        // Simulate an external iPhone POST /api/visits writing a second card.
        let mut ext = VisitBoard::load(&path).unwrap_or_default();
        let _ = ext.add(&NewVisit {
            column: "seen",
            title: "The Kiss",
            creator: "Gustav Klimt",
            ..NewVisit::default()
        });
        let _ = ext.save(&path);

        let msg = ui_state.reload_if_changed(true);
        assert_eq!(msg.as_deref(), Some("Visit board synced from disk."));
        assert_eq!(ui_state.board.cards.len(), 2);
        assert!(ui_state.board.cards.iter().any(|c| c.title == "The Kiss"));
        let _ = std::fs::remove_file(&path);
    }
}
