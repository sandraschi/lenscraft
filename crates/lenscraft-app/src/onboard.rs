//! First-run onboarding: what LensCraft does and does not do, the vision model, speech,
//! language, a home museum and the look. Shown while `setup.json` is missing; "Skip for
//! now" hides it for this session only and it returns next launch (as in devcraft).
//! Every check here is a real call (Ollama, speech-mcp); nothing is assumed to work.
use craft_biz_ui::skins::{self, SkinId, SkinState};
use egui::{Color32, Context, RichText};
use lenscraft_core::{
    setup_path, status, LensSetup, OllamaHttp, SpeechMcpHttp, SpeechTransport, WORLD_MUSEUMS,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Welcome,
    Vision,
    Speech,
    Museum,
    Look,
}

const STEPS: [Step; 5] = [
    Step::Welcome,
    Step::Vision,
    Step::Speech,
    Step::Museum,
    Step::Look,
];

impl Step {
    fn title(self) -> &'static str {
        match self {
            Step::Welcome => "Welcome",
            Step::Vision => "Vision model",
            Step::Speech => "Speech and language",
            Step::Museum => "Home museum",
            Step::Look => "Look",
        }
    }
    fn index(self) -> usize {
        STEPS.iter().position(|s| *s == self).unwrap_or(0)
    }
}

pub enum Outcome {
    None,
    Finished(LensSetup),
    Skipped,
}

pub struct Onboarding {
    pub open: bool,
    step: Step,
    draft: LensSetup,
    vision: Option<Result<String, String>>,
    speech: Option<Result<String, String>>,
    error: Option<String>,
}

/// Status colours with readable contrast on dark and on light (Daylight) skins.
fn ok_color(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(74, 222, 128)
    } else {
        Color32::from_rgb(21, 128, 61)
    }
}

fn bad_color(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(248, 113, 113)
    } else {
        Color32::from_rgb(185, 28, 28)
    }
}

impl Onboarding {
    /// Open when no setup exists yet.
    pub fn new(existing: Option<&LensSetup>) -> Self {
        Self {
            open: existing.is_none(),
            step: Step::Welcome,
            draft: existing.cloned().unwrap_or_default(),
            vision: None,
            speech: None,
            error: None,
        }
    }

    /// Run the wizard again (Help menu), starting from the current answers.
    pub fn reopen(&mut self, current: LensSetup) {
        *self = Self::new(Some(&current));
        self.open = true;
    }

    fn check_vision(&mut self) {
        self.vision = Some(
            OllamaHttp::from_env()
                .and_then(|t| status(&t, &self.draft.model))
                .map_err(|e| e.to_string())
                .and_then(|s| {
                    if s.ready {
                        Ok(format!(
                            "Ready: Ollama {} with {} (can see images).",
                            s.ollama_version.unwrap_or_default(),
                            s.model
                        ))
                    } else {
                        Err(format!(
                            "{}. Fix: start Ollama, then run `ollama pull {}` or pick another vision model.",
                            s.problem.unwrap_or_else(|| "not ready".to_string()),
                            s.model
                        ))
                    }
                }),
        );
    }

    fn check_speech(&mut self) {
        self.speech = Some(
            SpeechMcpHttp::from_env()
                .and_then(|s| s.tts_wav("LensCraft is ready.", "windows", "default"))
                .map(|wav| format!("speech-mcp answered with {} KB of audio.", wav.len() / 1024))
                .map_err(|e| {
                    format!("{e}. Guides still work as text; start speech-mcp to hear them.")
                }),
        );
    }

    pub fn show(&mut self, ctx: &Context, skin: &mut SkinState) -> Outcome {
        if !self.open {
            return Outcome::None;
        }
        let mut outcome = Outcome::None;
        egui::Window::new("Welcome to LensCraft")
            .collapsible(false)
            .resizable(false)
            .default_width(600.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for s in STEPS {
                        let label = format!("{}. {}", s.index() + 1, s.title());
                        if s == self.step {
                            ui.label(RichText::new(label).strong().underline());
                        } else {
                            ui.weak(label);
                        }
                    }
                });
                ui.separator();
                match self.step {
                    Step::Welcome => self.welcome(ui),
                    Step::Vision => self.vision_step(ui),
                    Step::Speech => self.speech_step(ui),
                    Step::Museum => self.museum_step(ui),
                    Step::Look => look_step(ui, skin),
                }
                if let Some(e) = &self.error {
                    ui.colored_label(bad_color(ui), e);
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if ui
                        .button("Skip for now")
                        .on_hover_text("Shows again next launch")
                        .clicked()
                    {
                        self.open = false;
                        outcome = Outcome::Skipped;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let i = self.step.index();
                        if i + 1 == STEPS.len() {
                            if ui.button(RichText::new("Finish").strong()).clicked() {
                                let mut done = self.draft.clone();
                                match done.save(&setup_path()) {
                                    Ok(()) => {
                                        self.open = false;
                                        outcome = Outcome::Finished(done);
                                    }
                                    Err(e) => self.error = Some(e.to_string()),
                                }
                            }
                        } else if ui.button("Next").clicked() {
                            self.error = None;
                            self.step = STEPS[i + 1];
                        }
                        if i > 0 && ui.button("Back").clicked() {
                            self.error = None;
                            self.step = STEPS[i - 1];
                        }
                    });
                });
            });
        outcome
    }

    fn welcome(&self, ui: &mut egui::Ui) {
        ui.label(RichText::new("What am I looking at?").size(18.0).strong());
        ui.label(
            "Photograph a painting, sculpture or building. LensCraft names up to three candidates \
             with the evidence for each, checks them against Wikidata and can tell you about the \
             work as text or speech, then answer follow-up questions.",
        );
        ui.add_space(6.0);
        ui.label(RichText::new("Runs on your machine").strong());
        ui.label("A local vision model (Ollama) looks at the photo. Wikidata and Wikipedia supply the facts. Nothing is uploaded elsewhere.");
        ui.add_space(6.0);
        ui.label(RichText::new("Honest by design").strong());
        ui.label(
            "It does not guess with confidence. 'Identified' needs the wall label, or Wikidata placing \
             the work in the museum you are in. Otherwise you get 'likely' or 'uncertain'.",
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new("Best tip: photograph the wall label together with the work.").italics(),
        );
    }

    fn vision_step(&mut self, ui: &mut egui::Ui) {
        ui.label("The vision model looks at your photo. gemma4:12b is the tested default; gemma4:26b named works more reliably in tests but needs 16 GB of graphics memory.");
        ui.horizontal(|ui| {
            let label = ui.label("Model:");
            ui.text_edit_singleline(&mut self.draft.model)
                .labelled_by(label.id);
            for m in ["gemma4:12b", "gemma4:26b"] {
                if ui.small_button(m).clicked() {
                    self.draft.model = m.to_string();
                    self.vision = None;
                }
            }
        });
        if ui.button("Check").clicked() {
            self.check_vision();
        }
        show_check(ui, &self.vision);
    }

    fn speech_step(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(
            &mut self.draft.speech,
            "Read guides aloud (needs speech-mcp on this machine)",
        );
        if ui.button("Check speech").clicked() {
            self.check_speech();
        }
        show_check(ui, &self.speech);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let label = ui.label("Language for guides and answers:");
            ui.add(egui::TextEdit::singleline(&mut self.draft.language).desired_width(48.0))
                .labelled_by(label.id);
            for l in ["en", "de", "fr", "it", "es", "ja"] {
                if ui.small_button(l).clicked() {
                    self.draft.language = l.to_string();
                }
            }
        });
    }

    fn museum_step(&mut self, ui: &mut egui::Ui) {
        ui.label("Optional. Your home museum becomes the default place, so Wikidata can confirm works that hang there. You can change the place at any time.");
        let current = self
            .draft
            .home_museum
            .as_deref()
            .and_then(|s| WORLD_MUSEUMS.iter().find(|m| m.slug == s))
            .map(|m| format!("{} ({})", m.name, m.city))
            .unwrap_or_else(|| "None".to_string());
        egui::ComboBox::from_id_salt("onboard_museum")
            .selected_text(current)
            .width(360.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.draft.home_museum, None, "None");
                for m in WORLD_MUSEUMS {
                    ui.selectable_value(
                        &mut self.draft.home_museum,
                        Some(m.slug.to_string()),
                        format!("{} ({})", m.name, m.city),
                    );
                }
            });
    }
}

fn look_step(ui: &mut egui::Ui, skin: &mut SkinState) {
    ui.label("Pick a skin. It applies at once and can be changed later under Edit > Preferences or with the Sun/Moon button. Daylight Studio is the light skin with at least 7:1 text contrast.");
    ui.horizontal_wrapped(|ui| {
        for id in SkinId::ALL {
            if ui.selectable_label(skin.skin == id, id.label()).clicked() {
                skin.select(id);
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label("Light or dark:");
        if skins::theme_toggle_button(ui, skin.skin == SkinId::DaylightStudio) {
            skin.toggle_daylight();
        }
    });
}

fn show_check(ui: &mut egui::Ui, result: &Option<Result<String, String>>) {
    match result {
        None => {
            ui.weak("Not checked yet.");
        }
        Some(Ok(msg)) => {
            ui.colored_label(ok_color(ui), msg);
        }
        Some(Err(msg)) => {
            ui.colored_label(bad_color(ui), msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    struct St {
        wizard: Onboarding,
        skin: SkinState,
        skipped: bool,
        fonts: bool,
    }

    #[test]
    fn first_run_opens_the_wizard_and_skip_only_closes_it() {
        let st = St {
            wizard: Onboarding::new(None),
            skin: SkinState::default(),
            skipped: false,
            fonts: false,
        };
        assert!(st.wizard.open, "no setup yet means the wizard opens");
        let mut h = Harness::builder()
            .with_size([1100.0, 800.0])
            .build_ui_state(
                |ui, st: &mut St| {
                    if !st.fonts {
                        craft_biz_ui::theme::install_fonts(ui.ctx());
                        st.fonts = true;
                        return;
                    }
                    if let Outcome::Skipped = st.wizard.show(ui.ctx(), &mut st.skin) {
                        st.skipped = true;
                    }
                },
                st,
            );
        h.run();
        assert!(h.query_by_label("What am I looking at?").is_some());
        h.get_by_label("Next").click();
        h.run();
        assert!(
            h.query_by_label("Model:").is_some(),
            "step 2 shows the model field"
        );
        h.get_by_label("Back").click();
        h.run();
        assert!(h.query_by_label("What am I looking at?").is_some());
        h.get_by_label("Skip for now").click();
        h.run();
        assert!(h.state().skipped);
        assert!(!h.state().wizard.open);
    }

    #[test]
    fn an_existing_setup_does_not_open_the_wizard() {
        let w = Onboarding::new(Some(&LensSetup::default()));
        assert!(!w.open);
    }
}
