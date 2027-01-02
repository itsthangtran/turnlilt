//! The pop-up button for how an answer speaks, for Settings and for the page of a project.

use rune::{El, PopupMenu, Tx};
use turnlilt_core::answers::SpeakingStyle;

use crate::app::Ui;
use crate::controls::{Colors, pop_up_button};

type Choice = (Option<SpeakingStyle>, &'static str);

/// What a project offers.
pub const OF_A_PROJECT: &[Choice] = &[
    (None, "Same as Settings"),
    (Some(SpeakingStyle::Natural), "Simple & Natural"),
    (Some(SpeakingStyle::Professional), "Professional"),
    (Some(SpeakingStyle::Casual), "Casual"),
];
/// What Settings offers.
pub const OF_THE_USER: &[Choice] = OF_A_PROJECT.split_at(1).1;
const WIDTH: f32 = 160.0;

fn title(choices: &[Choice], style: Option<SpeakingStyle>) -> &'static str {
    let choice = choices.iter().find(|(value, _)| *value == style);
    choice.map_or("", |(_, title)| title)
}

pub fn style_button(
    key: &'static str,
    name: &'static str,
    (choices, style): (&'static [Choice], Option<SpeakingStyle>),
    ready: bool,
    colors: &Colors,
    pick: impl Fn(&mut Ui, Option<SpeakingStyle>, &mut Tx) + Clone + 'static,
) -> El {
    let shown = title(choices, style);
    pop_up_button(key, name, shown, ready, colors)
        .w(WIDTH)
        .on_press(move |_: &mut Ui, tx: &mut Tx| {
            let menu = PopupMenu::picker(choices.iter().map(|(_, title)| (*title, *title)), shown);
            let pick = pick.clone();
            tx.popup_menu(menu, key, move |ui: &mut Ui, picked, tx| {
                let choice = choices.iter().find(|(_, title)| Some(*title) == picked);
                if let Some((style, _)) = choice {
                    pick(ui, *style, tx);
                }
            });
        })
}
