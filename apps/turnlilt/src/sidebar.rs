//! The sidebar of the Library, which the note window can show too.

use rune::{El, HasPopup, Tx, col, row, text};
use turnlilt_core::notes::Project;

use crate::app::Ui;
use crate::controls::{Colors, PLACE, SMALL_STRONG, Symbol, symbol, symbol_button, with_menu};
use crate::library::{Place, hex, pick_for_project, sidebar_menu};
use crate::naming::{self, Named};
use crate::project_choice::NO_PROJECT;
use crate::project_page::{add_menu, pick_to_add};
use crate::windows::{self, WindowId};

pub const WIDTH: f32 = 232.0;
/// The height of what stands beside the window's own buttons.
pub const BAND: f32 = 52.0;
/// The window's own buttons end before this.
pub const LIGHTS: f32 = 90.0;

/// In the note window it opens the Library at the chosen place.
pub fn view(ui: &Ui, window: WindowId, colors: &Colors) -> El {
    let library = &ui.library;
    let chosen = (window == WindowId::Library && !library.is_searching()).then_some(library.place);
    let place = |place: Place, key: String, name: &str, drawn| {
        place_row(
            window,
            place,
            key,
            name,
            drawn,
            chosen == Some(place),
            colors,
        )
    };
    let new = ui
        .naming
        .as_ref()
        .filter(|it| it.is_at(window, Named::NewProject));
    let header = row()
        .w_full()
        .h(24.0)
        .mt(14.0)
        .pl(8.0)
        .pr(4.0)
        .items_center()
        .justify_between()
        .child(
            text("Projects")
                .role("heading")
                .font(SMALL_STRONG)
                .color(colors.base.text_tertiary),
        )
        .child(
            symbol_button("add-project", "Add Project", Symbol::Plus, 22.0, colors)
                .has_popup(HasPopup::Menu)
                .on_press(move |_: &mut Ui, tx: &mut Tx| {
                    tx.popup_menu(add_menu(), "add-project", move |ui: &mut Ui, picked, tx| {
                        pick_to_add(ui, window, picked, tx);
                    });
                }),
        );
    let project = |project: &Project| {
        let what = Named::Project(project.id);
        let naming = ui.naming.as_ref().filter(|it| it.is_at(window, what));
        match naming {
            Some(naming) => name_row(naming, colors),
            None => {
                let id = project.id;
                let key = format!("project-{}", hex(&id.0));
                let name = project.name.as_str();
                let row = place(Place::Project(id), key.clone(), name, Symbol::Folder);
                with_menu(row, key, move |_, at, tx| {
                    tx.popup_menu(sidebar_menu(), at, move |ui: &mut Ui, picked, tx| {
                        pick_for_project(ui, window, id, picked, tx);
                    });
                })
            }
        }
    };
    let places = col()
        .key("places")
        .role("navigation")
        .label_static("Library")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(10.0)
        .py(4.0)
        .gap(2.0)
        .scroll(rune::ScrollSpec::default())
        .child(place(Place::Home, "home".to_owned(), "Home", Symbol::Home))
        .child(header)
        .children(library.projects.iter().map(project))
        .children(new.map(|it| name_row(it, colors)))
        .child(place(
            Place::NoProject,
            "no-project".to_owned(),
            NO_PROJECT,
            Symbol::Tray,
        ));
    col()
        .key("sidebar")
        .w(WIDTH)
        .h_full()
        .fill(colors.sidebar)
        .border_sides([0.0, 1.0, 0.0, 0.0], colors.separator)
        .child(
            row()
                .w_full()
                .h(BAND)
                .pr(12.0)
                .items_center()
                .justify_end()
                .window_drag()
                .child(
                    symbol_button(
                        "hide-sidebar",
                        "Hide Sidebar",
                        Symbol::Sidebar,
                        28.0,
                        colors,
                    )
                    .on_press(move |ui: &mut Ui, tx: &mut Tx| {
                        *ui.sidebar(window) = false;
                        tx.focus_when_shown("show-sidebar", tx.focus_visible());
                    }),
                ),
        )
        .child(places)
}

/// What brings the sidebar back.
pub fn show_button(window: WindowId, colors: &Colors) -> El {
    symbol_button(
        "show-sidebar",
        "Show Sidebar",
        Symbol::Sidebar,
        28.0,
        colors,
    )
    .on_press(move |ui: &mut Ui, tx: &mut Tx| {
        *ui.sidebar(window) = true;
        tx.focus_when_shown("hide-sidebar", tx.focus_visible());
    })
}

fn place_row(
    window: WindowId,
    place: Place,
    key: String,
    name: &str,
    drawn: Symbol,
    is_chosen: bool,
    colors: &Colors,
) -> El {
    let row = row()
        .key(key)
        .role("button")
        .label(name)
        .a11y_selected(is_chosen)
        .focusable(true)
        .w_full()
        .h(28.0)
        .px(8.0)
        .gap(8.0)
        .items_center()
        .radius(6.0)
        .hover(colors.hover)
        .focus_ring(3.0, 0.0, colors.base.accent)
        .on_press(move |ui: &mut Ui, tx: &mut Tx| {
            ui.go(place);
            if window != WindowId::Library {
                windows::open(ui, tx, WindowId::Library);
            }
        })
        .child(symbol(drawn, 16.0, colors.base.accent))
        .child(
            text(name)
                .font(PLACE)
                .color(colors.base.text_primary)
                .truncate()
                .grow(1.0)
                .min_w(0.0)
                .help_when_truncated(name),
        );
    if is_chosen {
        row.fill(colors.chosen)
    } else {
        row
    }
}

fn name_row(naming: &naming::Naming, colors: &Colors) -> El {
    row()
        .w_full()
        .min_h(28.0)
        .pl(8.0)
        .gap(2.0)
        .child(symbol(Symbol::Folder, 16.0, colors.base.accent).mt(6.0))
        .child(naming::field(naming, PLACE, colors))
}

impl Ui {
    /// Whether this window shows its sidebar.
    pub const fn sidebar(&mut self, window: WindowId) -> &mut bool {
        match window {
            WindowId::Note => &mut self.note_sidebar,
            WindowId::Library | WindowId::Settings => &mut self.library.sidebar,
        }
    }
}
