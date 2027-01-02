//! Settings: the shortcut for Hide Captions, how long new recordings keep their audio, how the
//! captions look, and the projects for answers. The controls show what the core has saved, never
//! what the user just asked for.

mod answers;

use rune::{Cx, El, LiveRegion, PopupMenu, Tx, col, row, text};
use turnlilt_core::{CaptionStyle, KeepAudio, Shortcut, TextSize};

use crate::app::Ui;
use crate::controls::{Colors, HELP, LABEL, field_problem, focus_first, pop_up_button};
use crate::messages;
use crate::panel_content::{OPACITIES, SIZES, percent};
use answers::AnswerControls;
pub use answers::has_claude_code;

/// The height is the most that it gets, which fits under the menu bar and above the Dock of a
/// screen with 900 points. The rest scrolls.
pub const SIZE: (f32, f32) = (560.0, 720.0);
const LABELS: f32 = 176.0;

/// What Settings knows beyond the saved preferences.
#[derive(Default)]
pub struct Settings {
    pub answers: AnswerControls,
    /// A Keep Audio change waits for the core.
    pub saving_keep_audio: bool,
    /// Stays until a save works. Choosing again is the only way to retry.
    pub keep_audio_not_saved: bool,
    /// The captions as the newest change wants them, while the core saves.
    pub saving_captions: Option<CaptionStyle>,
    key: Option<char>,
}

const MODIFIERS: [Shortcut; 12] = {
    const fn held(keys: &[u8]) -> Shortcut {
        let mut shortcut = Shortcut {
            key: 'A',
            control: false,
            alt: false,
            shift: false,
            command: false,
        };
        let mut index = 0;
        while index < keys.len() {
            match keys[index] {
                b'c' => shortcut.control = true,
                b'o' => shortcut.alt = true,
                b's' => shortcut.shift = true,
                _ => shortcut.command = true,
            }
            index += 1;
        }
        shortcut
    }
    [
        held(b"c"),
        held(b"m"),
        held(b"cm"),
        held(b"co"),
        held(b"om"),
        held(b"cs"),
        held(b"sm"),
        held(b"com"),
        held(b"csm"),
        held(b"cos"),
        held(b"osm"),
        held(b"cosm"),
    ]
};
const OFF: &str = "Off";
const ON: &str = "On";

const KEEP_AUDIO: [(KeepAudio, &str); 5] = [
    (KeepAudio::Off, OFF),
    (KeepAudio::Days7, "7 Days"),
    (KeepAudio::Days30, "30 Days"),
    (KeepAudio::Days90, "90 Days"),
    (KeepAudio::UntilDeleted, "Until Deleted"),
];

const fn size_title(size: TextSize) -> &'static str {
    match size {
        TextSize::S => "Small",
        TextSize::M => "Medium",
        TextSize::L => "Large",
        TextSize::XL => "Extra Large",
    }
}

const fn on_or_off(wanted: bool) -> &'static str {
    if wanted { ON } else { OFF }
}

fn keys() -> impl Iterator<Item = char> {
    ('A'..='Z').chain('0'..='9')
}

fn modifiers(shortcut: &Shortcut) -> String {
    let symbols: String = held(shortcut).map(|(symbol, _)| symbol).collect();
    let words: Vec<_> = held(shortcut).map(|(_, word)| word).collect();
    format!("{symbols}  {}", words.join("-"))
}

fn held(shortcut: &Shortcut) -> impl Iterator<Item = (char, &'static str)> {
    [
        (shortcut.control, '⌃', "Control"),
        (shortcut.alt, '⌥', "Option"),
        (shortcut.shift, '⇧', "Shift"),
        (shortcut.command, '⌘', "Command"),
    ]
    .into_iter()
    .filter_map(|(held, symbol, word)| held.then_some((symbol, word)))
}

const fn audio_help(keep_audio: KeepAudio) -> &'static str {
    match keep_audio {
        KeepAudio::Off => "Notes and transcripts are kept. Audio isn’t.",
        KeepAudio::Days7 => {
            "Audio stays on this Mac for 7 days, then it’s deleted. Applies to new recordings."
        }
        KeepAudio::Days30 => {
            "Audio stays on this Mac for 30 days, then it’s deleted. Applies to new recordings."
        }
        KeepAudio::Days90 => {
            "Audio stays on this Mac for 90 days, then it’s deleted. Applies to new recordings."
        }
        KeepAudio::UntilDeleted => {
            "Audio stays on this Mac until you delete it. Applies to new recordings."
        }
    }
}

impl Ui {
    fn choose_shortcut(&mut self, shortcut: Option<Shortcut>) {
        if let Some(saved) = self.saved_shortcut() {
            self.settings.key = Some(saved.key);
        }
        self.set_hide_shortcut(shortcut);
    }

    fn saved_shortcut(&self) -> Option<Shortcut> {
        self.preferences()?.hide_shortcut
    }

    pub fn keep_audio_problem(&self) -> Option<&'static str> {
        self.settings
            .keep_audio_not_saved
            .then_some(messages::SETTING_NOT_SAVED)
    }

    fn shortcut_key(&self) -> char {
        self.saved_shortcut()
            .map_or(self.settings.key.unwrap_or('A'), |shortcut| shortcut.key)
    }

    fn choose_modifiers(&mut self, picked: &str) {
        let shortcut = match picked {
            OFF => None,
            index => {
                let Some(held) = index.parse().ok().and_then(|at: usize| MODIFIERS.get(at)) else {
                    return;
                };
                Some(Shortcut {
                    key: self.shortcut_key(),
                    ..*held
                })
            }
        };
        self.choose_shortcut(shortcut);
    }

    fn choose_key(&mut self, picked: &str) {
        let saved = self.saved_shortcut();
        if let (Some(held), Some(key)) = (saved, picked.chars().next()) {
            self.choose_shortcut(Some(Shortcut { key, ..held }));
        }
    }

    fn choose_keep_audio(&mut self, picked: &str) {
        if let Some((keep_audio, _)) = KEEP_AUDIO.iter().find(|(_, title)| *title == picked) {
            self.set_keep_audio(*keep_audio);
        }
    }

    fn captions(&self) -> CaptionStyle {
        self.preferences().map(|it| it.captions).unwrap_or_default()
    }

    fn choose_size(&mut self, picked: &str) {
        if let Some(size) = SIZES.into_iter().find(|it| size_title(*it) == picked) {
            self.set_captions(CaptionStyle {
                size,
                ..self.captions()
            });
        }
    }

    fn choose_opacity(&mut self, picked: &str) {
        if let Some(opacity) = OPACITIES.into_iter().find(|it| percent(*it) == picked) {
            self.set_captions(CaptionStyle {
                opacity,
                ..self.captions()
            });
        }
    }

    fn choose_vietnamese(&mut self, picked: &str) {
        self.set_captions(CaptionStyle {
            vietnamese: picked == ON,
            ..self.captions()
        });
    }

    fn choose_sharing(&mut self, picked: &str) {
        self.set_captions(CaptionStyle {
            hides_while_shared: picked == ON,
            ..self.captions()
        });
    }
}

fn menu(
    button: El,
    key: &'static str,
    build: impl Fn(&Ui) -> PopupMenu + 'static,
    pick: fn(&mut Ui, &str),
) -> El {
    button.on_press(move |ui: &mut Ui, tx: &mut Tx| {
        tx.popup_menu(build(ui), key, move |ui: &mut Ui, picked, _| {
            if let Some(picked) = picked {
                pick(ui, picked);
            }
        });
    })
}

fn modifiers_menu(ui: &Ui) -> PopupMenu {
    let saved = ui.saved_shortcut();
    let titles = MODIFIERS.iter().map(modifiers).enumerate();
    let titles = titles.map(|(index, title)| (index.to_string(), title));
    let index = saved.and_then(|saved| {
        let key = saved.key;
        MODIFIERS
            .iter()
            .position(|it| Shortcut { key, ..*it } == saved)
    });
    PopupMenu::picker(
        std::iter::once((OFF.to_owned(), OFF.to_owned())).chain(titles),
        &index.map_or(OFF.to_owned(), |index| index.to_string()),
    )
}

fn key_menu(ui: &Ui) -> PopupMenu {
    PopupMenu::picker(
        keys().map(|key| (key.to_string(), key.to_string())),
        &ui.shortcut_key().to_string(),
    )
}

fn keep_audio_title(ui: &Ui) -> &'static str {
    let saved = ui.preferences().map(|it| it.keep_audio);
    let title = KEEP_AUDIO.iter().find(|(value, _)| Some(*value) == saved);
    title.map_or(OFF, |(_, title)| title)
}

fn keep_audio_menu(ui: &Ui) -> PopupMenu {
    PopupMenu::picker(
        KEEP_AUDIO.map(|(_, title)| (title, title)),
        keep_audio_title(ui),
    )
}

fn size_menu(ui: &Ui) -> PopupMenu {
    let titles = SIZES.map(size_title);
    PopupMenu::picker(
        titles.map(|title| (title, title)),
        size_title(ui.captions().size),
    )
}

fn opacity_menu(ui: &Ui) -> PopupMenu {
    let titles = OPACITIES.map(percent);
    PopupMenu::picker(
        titles.map(|title| (title, title)),
        percent(ui.captions().opacity),
    )
}

fn vietnamese_menu(ui: &Ui) -> PopupMenu {
    let title = on_or_off(ui.captions().vietnamese);
    PopupMenu::picker([(ON, ON), (OFF, OFF)], title)
}

fn sharing_menu(ui: &Ui) -> PopupMenu {
    let title = on_or_off(ui.captions().hides_while_shared);
    PopupMenu::picker([(ON, ON), (OFF, OFF)], title)
}

fn caption_settings(ui: &Ui, colors: &Colors) -> [El; 4] {
    let ready = ui.preferences().is_some() && ui.settings.saving_captions.is_none();
    let captions = ui.captions();
    let failed = ui.problems.captions_not_saved;
    let problem = failed.then_some(messages::CAPTIONS_NOT_SAVED);
    let button = |key, name, title| pop_up_button(key, name, title, ready, colors);
    let size = menu(
        button("size", "Text size", size_title(captions.size)),
        "size",
        size_menu,
        Ui::choose_size,
    );
    let opacity = menu(
        button("opacity", "Panel opacity", percent(captions.opacity)),
        "opacity",
        opacity_menu,
        Ui::choose_opacity,
    );
    let vietnamese = menu(
        button(
            "vietnamese",
            "Show Vietnamese",
            on_or_off(captions.vietnamese),
        ),
        "vietnamese",
        vietnamese_menu,
        Ui::choose_vietnamese,
    );
    let sharing = menu(
        button(
            "sharing",
            "Hide while sharing",
            on_or_off(captions.hides_while_shared),
        ),
        "sharing",
        sharing_menu,
        Ui::choose_sharing,
    );
    let unknown = (ui.is_screen_captured)().is_none();
    [
        setting(
            "Text size:",
            size.w(140.0).self_start(),
            "The panel grows with its captions.",
            problem,
            colors,
        ),
        setting(
            "Panel opacity:",
            opacity.w(140.0).self_start(),
            "Lets you see what is behind the panel. The captions stay solid.",
            None,
            colors,
        ),
        setting(
            "Show Vietnamese:",
            vietnamese.w(140.0).self_start(),
            "Translates each sentence of the call on this Mac. The note keeps it too.",
            None,
            colors,
        ),
        setting(
            "Hide while sharing:",
            sharing.w(140.0).self_start(),
            "Hides the captions when your screen is shared or recorded. Others may still see them for a moment.",
            unknown.then_some(messages::SHARING_UNKNOWN),
            colors,
        ),
    ]
}

pub fn view(ui: &Ui, cx: &mut Cx<Ui>) -> El {
    let colors = Colors::of(cx);
    let saved = ui.preferences();
    let shortcut = saved.and_then(|saved| saved.hide_shortcut);
    let held = shortcut.as_ref().map_or(OFF.to_owned(), modifiers);
    let ready = saved.is_some() && !ui.saving_shortcut;
    let shortcut_controls = row()
        .gap(8.0)
        .child(
            menu(
                pop_up_button("modifiers", "Shortcut modifiers", &held, ready, &colors),
                "modifiers",
                modifiers_menu,
                Ui::choose_modifiers,
            )
            .w(248.0),
        )
        .child(
            menu(
                pop_up_button(
                    "key",
                    "Shortcut key",
                    &ui.shortcut_key().to_string(),
                    ready && shortcut.is_some(),
                    &colors,
                ),
                "key",
                key_menu,
                Ui::choose_key,
            )
            .w(56.0),
        );
    let keep_audio = menu(
        pop_up_button(
            "keep-audio",
            "Keep audio",
            keep_audio_title(ui),
            saved.is_some() && !ui.settings.saving_keep_audio,
            &colors,
        ),
        "keep-audio",
        keep_audio_menu,
        Ui::choose_keep_audio,
    )
    .w(140.0)
    .self_start();
    let problem = ui.problems.beside_captions();
    focus_first(col(), "modifiers")
        .key("settings")
        .w_full()
        .max_h(SIZE.1)
        .scroll(rune::ScrollSpec::default())
        .padding(24.0)
        .gap(18.0)
        .fill(colors.window)
        .child(setting(
            "Hide Captions shortcut:",
            shortcut_controls,
            "Works in every app. It only hides, and never shows them again.",
            problem.as_deref(),
            &colors,
        ))
        .child(setting(
            "Keep audio:",
            keep_audio,
            audio_help(saved.map_or(KeepAudio::Off, |saved| saved.keep_audio)),
            ui.keep_audio_problem(),
            &colors,
        ))
        .children(caption_settings(ui, &colors))
        .children(answers::view(ui, &colors))
}

fn setting(
    label: &'static str,
    control: El,
    help: &'static str,
    problem: Option<&str>,
    colors: &Colors,
) -> El {
    row()
        .w_full()
        .gap(10.0)
        .child(
            row().w(LABELS).justify_end().child(
                text(label)
                    .font(LABEL)
                    .color(colors.base.text_primary)
                    .mt(3.0),
            ),
        )
        .child(
            col()
                .grow(1.0)
                .gap(6.0)
                .child(control)
                .child(
                    text(help)
                        .font(HELP)
                        .color(colors.base.text_tertiary)
                        .wrap()
                        .w_full(),
                )
                .children(
                    problem.map(|problem| field_problem(problem, LiveRegion::Polite, colors)),
                ),
        )
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
