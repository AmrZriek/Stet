mod hotkeys;
mod proof;

use iced::advanced::text::{Highlighter, highlighter::Format};
use iced::keyboard::{Key, key::Named};
use iced::widget::text_editor::{self, Action, Binding};
use iced::widget::{
    button, column, container, mouse_area, opaque, pin, responsive, row, scrollable, stack, text,
};
use iced::{Color, Element, Length, Point, Size, Subscription, Task, Theme, time, window};
use std::ops::Range;
use std::time::Duration;
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

fn main() -> iced::Result {
    iced::application(App::new, update, view)
        .title("Stet V2 — isolated P0 proof")
        .subscription(|_| {
            Subscription::batch([
                time::every(Duration::from_millis(50)).map(|_| Message::Tick),
                window::open_events().map(Message::WindowOpened),
            ])
        })
        .theme(light_theme)
        .window(window::Settings {
            size: Size::new(900.0, 560.0),
            min_size: Some(Size::new(560.0, 440.0)),
            ..window::Settings::default()
        })
        .run()
}

fn light_theme(_: &App) -> Theme {
    Theme::Light
}

struct App {
    proof: proof::Proof,
    document: text_editor::Content,
    edit: text_editor::Content,
    spans: Vec<(usize, usize, usize, bool)>,
    highlights: LineHighlights,
    active: Option<usize>,
    menu: bool,
    editing: bool,
    large: bool,
    copied: String,
    status: String,
    pump: Option<hotkeys::HotkeyPump>,
    tray: Option<TrayIcon>,
    tray_attempted: bool,
    /// Last pointer position inside the review editor, in editor coordinates
    /// (used to hit-test right-clicks).
    pointer: Point,
    tray_open: Option<MenuId>,
    tray_quit: Option<MenuId>,
    activations: usize,
    menu_index: usize,
    window: Option<window::Id>,
    /// Change the open popup acts on. Frozen when the popup opens so that later
    /// editor caret movement can never retarget a pending action.
    target: Option<usize>,
    /// Popup anchor in window coordinates, captured when the popup opens.
    anchor: Point,
    /// Live pointer position in window coordinates, or `None` before the first
    /// move over the page.
    window_pointer: Option<Point>,
    pressed: Option<usize>,
}

#[derive(Clone, Debug)]
enum Message {
    Tick,
    WindowOpened(window::Id),
    MenuStep(bool),
    MenuAccept,
    Document(Action),
    Edit(Action),
    OpenMenu,
    Pointer(Point),
    PointerWindow(Point),
    PointerExit,
    RightClick,
    ReviewRelease,
    CloseMenu,
    StartEdit,
    SaveEdit,
    Restore,
    CopyChange,
    CopyAll,
    CopySelection,
    SwitchFixture,
    Quit,
}

impl App {
    fn new() -> Self {
        Self::with_pump(Some(hotkeys::start()))
    }

    #[cfg(test)]
    fn test_app() -> Self {
        Self::with_pump(None)
    }

    fn with_pump(pump: Option<hotkeys::HotkeyPump>) -> Self {
        let proof = proof::Proof::new(proof::Fixture::small());
        let (rendered, spans) = proof.render_review();
        Self {
            proof,
            document: text_editor::Content::with_text(&rendered),
            edit: text_editor::Content::new(),
            highlights: line_highlights(&rendered, &spans),
            spans,
            active: None,
            menu: false,
            editing: false,
            large: false,
            copied: String::new(),
            status: "Fixture only. No application, clipboard or user document access.".into(),
            pump,
            tray: None,
            tray_attempted: false,
            pointer: Point::ORIGIN,
            tray_open: None,
            tray_quit: None,
            activations: 0,
            menu_index: 0,
            window: None,
            target: None,
            anchor: KEYBOARD_ANCHOR,
            window_pointer: None,
            pressed: None,
        }
    }

    fn refresh(&mut self) {
        let (rendered, spans) = self.proof.render_review();
        self.document = text_editor::Content::with_text(&rendered);
        self.highlights = line_highlights(&rendered, &spans);
        self.spans = spans;
    }

    fn cursor_change(&self) -> Option<usize> {
        let cursor = self.document.cursor();
        let position = cursor.selection.unwrap_or(cursor.position);
        // iced's cosmic-text editor exposes UTF-8 byte columns, not graphemes.
        let offset: usize = (0..position.line)
            .filter_map(|line| self.document.line(line))
            .map(|line| line.text.len() + 1)
            .sum();
        let byte = offset + position.column;
        change_at_byte(&self.spans, byte)
    }

    /// Non-empty selection test that does not materialise the selected text, so
    /// pointer movement over large selections stays allocation-free.
    fn selection_is_empty(&self) -> bool {
        let cursor = self.document.cursor();
        cursor
            .selection
            .is_none_or(|selection| selection == cursor.position)
    }

    fn popup_target(&self) -> Option<usize> {
        self.target.filter(|_| self.menu || self.editing)
    }

    fn close_popup(&mut self) {
        self.menu = false;
        self.editing = false;
        self.target = None;
        self.pressed = None;
    }

    fn open_popup(&mut self, id: usize, anchor: Point) {
        self.target = Some(id);
        self.anchor = anchor;
        self.menu = true;
        self.editing = false;
        self.menu_index = 0;
    }

    /// Anchor for a popup that has no press position of its own (keyboard open):
    /// the last mouse position when there is one, otherwise a fixed spot inside
    /// the review area. `popup_position` keeps it inside the window either way.
    fn anchor_candidate(&self) -> Point {
        self.window_pointer.unwrap_or(KEYBOARD_ANCHOR)
    }

    fn show_tray(&mut self) -> Result<(), String> {
        let open = MenuItem::new("Show fixture proof", true, None);
        let quit = MenuItem::new("Quit proof", true, None);
        let menu = Menu::with_items(&[&open, &quit]).map_err(|err| err.to_string())?;
        let icon = Icon::from_rgba([24, 97, 84, 255].repeat(16 * 16), 16, 16)
            .map_err(|err| err.to_string())?;
        let tray = TrayIconBuilder::new()
            .with_tooltip("Stet V2 — isolated P0 proof")
            .with_icon(icon)
            .with_menu(Box::new(menu))
            .build()
            .map_err(|err| err.to_string())?;
        self.tray_open = Some(open.id().clone());
        self.tray_quit = Some(quit.id().clone());
        self.tray = Some(tray);
        Ok(())
    }
}

fn change_at_byte(spans: &[(usize, usize, usize, bool)], byte: usize) -> Option<usize> {
    spans
        .iter()
        .find(|&&(_, start, end, _)| start <= byte && byte < end)
        .map(|&(id, _, _, _)| id)
}

fn update(app: &mut App, message: Message) -> Task<Message> {
    match message {
        Message::WindowOpened(id) => app.window = Some(id),
        Message::MenuStep(forward) => {
            app.menu_index = (app.menu_index + if forward { 1 } else { 3 }) % 4
        }
        Message::MenuAccept => {
            return update(app, menu_action(app.menu_index));
        }
        Message::Tick => {
            if !app.tray_attempted {
                app.tray_attempted = true;
                if let Err(error) = app.show_tray() {
                    app.status = format!("Tray unavailable: {error}");
                }
            }
            // Draining one event per iteration keeps the pump borrow out of the
            // body, which mutates `app`.
            while let Some(event) = app
                .pump
                .as_ref()
                .and_then(|pump| pump.receiver.try_recv().ok())
            {
                app.activations += 1;
                app.status = format!(
                    "{} activation #{} — delivered after {:?}",
                    event.binding,
                    app.activations,
                    event.received_at.elapsed()
                );
                // A hotkey must not replace an in-progress edit or its target.
                if !app.editing {
                    app.active = app.cursor_change();
                    if let Some(id) = app.active {
                        app.open_popup(id, app.anchor_candidate());
                    }
                }
            }
            while let Ok(event) = MenuEvent::receiver().try_recv() {
                if Some(&event.id) == app.tray_open.as_ref() {
                    // Same rule as the hotkey: never replace an in-progress edit.
                    if !app.editing {
                        app.active = app.cursor_change();
                        if let Some(id) = app.active {
                            app.open_popup(id, app.anchor_candidate());
                        }
                    }
                    app.status = "Tray menu received: fixture proof remains open.".into();
                    if let Some(id) = app.window {
                        return window::minimize(id, false).chain(window::gain_focus(id));
                    }
                } else if Some(&event.id) == app.tray_quit.as_ref() {
                    return iced::exit();
                }
            }
            while TrayIconEvent::receiver().try_recv().is_ok() {
                app.status = "Tray icon clicked. Use its menu to show or quit the proof.".into();
            }
        }
        Message::Document(action) => {
            if app.editing {
                // The edit popup is modal: the document ignores every action,
                // including clicks, until Enter saves or Escape cancels.
                return Task::none();
            }

            if app.target.is_some() && app.menu {
                // The action popup owns the keyboard. Only deliberate pointer
                // actions are forwarded to the editor, so drag-select and
                // double-click word selection keep working; they also dismiss
                // the popup. Motion and edit actions are ignored so no key press
                // can retarget or hide an open popup.
                match action {
                    Action::Click(point) => {
                        app.document.perform(Action::Click(point));
                        app.active = app.cursor_change();
                        app.close_popup();
                    }
                    Action::Drag(point) => {
                        app.document.perform(Action::Drag(point));
                        app.active = app.cursor_change();
                        app.close_popup();
                    }
                    Action::SelectWord | Action::SelectLine | Action::SelectAll => {
                        app.document.perform(action);
                        app.active = app.cursor_change();
                        app.close_popup();
                    }
                    Action::Scroll { .. } => app.document.perform(action),
                    _ => {}
                }
            } else if !matches!(action, Action::Edit(_)) {
                // Press only positions the caret and arms the candidate target; the
                // wrapper mouse_area's on_release decides click vs drag-selection.
                match action {
                    Action::Click(point) => {
                        app.document.perform(Action::Click(point));
                        let target = app.cursor_change();
                        app.active = target;
                        app.pressed = target;
                    }
                    Action::Drag(point) => {
                        app.document.perform(Action::Drag(point));
                        app.active = app.cursor_change();
                        if !app.selection_is_empty() {
                            app.pressed = None;
                        }
                    }
                    Action::SelectWord => {
                        app.document.perform(Action::SelectWord);
                        app.active = app.cursor_change();
                        app.pressed = None;
                    }
                    Action::SelectLine => {
                        app.document.perform(Action::SelectLine);
                        app.active = app.cursor_change();
                        app.pressed = None;
                    }
                    Action::SelectAll => {
                        app.document.perform(Action::SelectAll);
                        app.active = app.cursor_change();
                        app.pressed = None;
                    }
                    _ => {
                        app.document.perform(action);
                        app.active = app.cursor_change();
                    }
                }
            }
        }
        Message::Edit(action) => app.edit.perform(action),
        Message::Pointer(point) => app.pointer = point,
        Message::PointerWindow(point) => app.window_pointer = Some(point),
        Message::PointerExit => app.pressed = None,
        Message::RightClick => {
            if app.editing {
                // The edit popup keeps its target and unsaved text: a right-click
                // on the document must not replace it.
                return Task::none();
            }
            app.document.perform(Action::Click(app.pointer));
            app.active = app.cursor_change();
            match app.active {
                Some(id) => app.open_popup(id, app.anchor_candidate()),
                None => app.close_popup(),
            }
            return iced::widget::operation::focus("proof");
        }
        Message::ReviewRelease => {
            // Left-button release disambiguates click vs drag-selection: an empty
            // selection on the armed change opens its popup; any real selection,
            // empty-area release, or release while a popup is open only clears.
            if app.editing || app.menu {
                app.pressed = None;
                return Task::none();
            }
            if let Some(id) = app.pressed.take() {
                if app.selection_is_empty() && app.cursor_change() == Some(id) {
                    app.active = Some(id);
                    app.open_popup(id, app.anchor_candidate());
                    return iced::widget::operation::focus("proof");
                }
                app.active = app.cursor_change();
            }
        }
        Message::OpenMenu => {
            app.active = app.cursor_change();
            match app.active {
                Some(id) => app.open_popup(id, app.anchor_candidate()),
                None => app.close_popup(),
            }
        }
        Message::CloseMenu => {
            app.close_popup();
            return iced::widget::operation::focus("proof");
        }
        Message::StartEdit => {
            if let Some(id) = app.target {
                let value = app.proof.copy_change(id).unwrap_or_default();
                app.edit = text_editor::Content::with_text(&value);
                app.editing = true;
                app.menu = false;
                return iced::widget::operation::focus("edit");
            }
        }
        Message::SaveEdit => {
            if let Some(id) = app.target {
                let value = app.edit.text();
                app.proof.edit(id, value.trim_end_matches('\n'));
                app.refresh();
                app.status = format!("Edited change #{id} in fixture memory.");
                app.close_popup();
                return iced::widget::operation::focus("proof");
            }
        }
        Message::Restore => {
            if let Some(id) = app.target {
                app.proof.restore(id);
                app.refresh();
                app.close_popup();
                app.status = format!("Restored original change #{id} in fixture memory.");
            }
        }
        Message::CopyChange => {
            if let Some(id) = app.target {
                app.copied = app.proof.copy_change(id).unwrap_or_default();
                app.close_popup();
                app.status = format!("Copied change #{id} into in-memory payload only.");
            }
        }
        Message::CopyAll => {
            app.copied = app.proof.copy_all();
            app.status = format!(
                "Copied {} bytes into in-memory payload only.",
                app.copied.len()
            );
        }
        Message::CopySelection => {
            app.copied = app.document.selection().unwrap_or_default();
            app.status = format!(
                "Copied {} selected bytes into memory only.",
                app.copied.len()
            );
        }
        Message::SwitchFixture => {
            app.large = !app.large;
            app.proof = proof::Proof::new(if app.large {
                proof::Fixture::large()
            } else {
                proof::Fixture::small()
            });
            app.active = None;
            app.close_popup();
            app.refresh();
            app.status = if app.large {
                "100,000-character fixture loaded in memory.".into()
            } else {
                "Small Unicode/RTL fixture loaded in memory.".into()
            };
        }
        Message::Quit => return iced::exit(),
    }
    Task::none()
}

fn menu_action(index: usize) -> Message {
    match index {
        0 => Message::StartEdit,
        1 => Message::Restore,
        2 => Message::CopyChange,
        _ => Message::CloseMenu,
    }
}

fn safe_binding(
    press: text_editor::KeyPress,
    editor: bool,
    menu: bool,
) -> Option<Binding<Message>> {
    if !matches!(press.status, text_editor::Status::Focused { .. }) {
        return None;
    }
    if press.key == Key::Named(Named::Escape) {
        return Some(Binding::Custom(Message::CloseMenu));
    }
    if press.key == Key::Named(Named::Enter) {
        return Some(Binding::Custom(if editor {
            Message::SaveEdit
        } else if menu {
            Message::MenuAccept
        } else {
            Message::OpenMenu
        }));
    }
    if menu
        && matches!(
            press.key,
            Key::Named(Named::ArrowDown | Named::ArrowUp | Named::Tab)
        )
    {
        let forward = press.key != Key::Named(Named::ArrowUp) && !press.modifiers.shift();
        return Some(Binding::Custom(Message::MenuStep(forward)));
    }
    if !editor && press.key == Key::Named(Named::F10) && press.modifiers.shift() {
        return Some(Binding::Custom(Message::OpenMenu));
    }
    match Binding::<Message>::from_key_press(press) {
        Some(Binding::Copy) if !editor => Some(Binding::Custom(Message::CopySelection)),
        Some(Binding::Copy | Binding::Cut | Binding::Paste | Binding::Sequence(_)) => None,
        other => other,
    }
}

fn review(app: &App) -> Element<'_, Message> {
    let editor = iced::widget::text_editor(&app.document)
        .id("proof")
        .padding(0)
        .on_action(Message::Document)
        .highlight_with::<DiffHighlight>(app.highlights.clone(), |removed, _| Format {
            color: Some(if *removed {
                Color::from_rgb8(152, 43, 35)
            } else {
                Color::from_rgb8(8, 104, 82)
            }),
            font: None,
        })
        .key_binding(|press| safe_binding(press, false, app.menu && app.target.is_some()))
        .size(20)
        .height(Length::Fill);
    mouse_area(editor)
        .on_move(Message::Pointer)
        .on_right_press(Message::RightClick)
        .on_release(Message::ReviewRelease)
        .on_exit(Message::PointerExit)
        .into()
}

/// Fallback anchor for a keyboard-opened popup when the pointer has never moved
/// over the page: just inside the review area of the default `900 x 560` window.
const KEYBOARD_ANCHOR: Point = Point::new(48.0, 200.0);

fn popup(app: &App, target: usize, window: Size) -> Element<'_, Message> {
    let mut content = column![
        text(format!("Change #{target}")),
        text(format!(
            "Original: {}",
            app.proof.original_change(target).unwrap_or_default()
        ))
        .size(14)
    ]
    .spacing(6);
    if app.editing {
        content = content
            .push(text("Enter saves · Escape cancels").size(13))
            .push(
                iced::widget::text_editor(&app.edit)
                    .id("edit")
                    .on_action(Message::Edit)
                    .key_binding(|press| safe_binding(press, true, false))
                    .height(70),
            )
            .push(
                row![
                    button("Save").on_press(Message::SaveEdit),
                    button("Cancel").on_press(Message::CloseMenu)
                ]
                .spacing(8),
            );
    } else {
        content =
            content.push(text("↑/↓ or Tab to choose · Enter to act · Escape closes").size(13));
        for (index, label) in ["Edit", "Restore original", "Copy change to memory", "Close"]
            .iter()
            .enumerate()
        {
            let action = button(*label)
                .on_press(menu_action(index))
                .width(Length::Fill)
                .style(if index == app.menu_index {
                    button::primary
                } else {
                    button::secondary
                });
            content = content.push(action);
        }
    }
    let size = Size::new(
        380.0_f32.min((window.width - 16.0).max(1.0)),
        (if app.editing { 215.0_f32 } else { 250.0 }).min((window.height - 16.0).max(1.0)),
    );
    let body = container(scrollable(content).height(Length::Fill))
        .padding(10)
        .width(size.width)
        .height(size.height)
        .style(container::bordered_box);
    pin(opaque(body))
        .position(popup_position(app.anchor, window, size))
        .into()
}

/// Places the popup below the anchor when that fits, otherwise above it, so the
/// point it was opened from stays uncovered. Guarantee: the anchor is not
/// covered whenever the window is at least `2 * popup.height + 2 * GAP` tall.
/// A shorter window cannot avoid the anchor at all, so the popup is kept fully
/// inside the window and pushed to the edge furthest from the anchor. Callers
/// pass a popup no larger than the window (`popup` caps both dimensions at
/// `window - 16`).
fn popup_position(anchor: Point, window: Size, popup: Size) -> Point {
    const GAP: f32 = 12.0;

    let x = anchor.x.clamp(0.0, (window.width - popup.width).max(0.0));
    let max_y = (window.height - popup.height).max(0.0);
    let below = anchor.y + GAP;
    let above = anchor.y - popup.height - GAP;
    let y = if below <= max_y {
        below
    } else if above >= 0.0 {
        above
    } else if anchor.y > window.height / 2.0 {
        0.0
    } else {
        max_y
    };

    Point::new(x, y)
}

fn view(app: &App) -> Element<'_, Message> {
    responsive(move |size| {
        let mut layers = stack![
            mouse_area(page(app))
                .on_move(Message::PointerWindow)
                .on_press(Message::CloseMenu)
        ];

        if let Some(target) = app.popup_target() {
            layers = layers.push(popup(app, target, size));
        }

        layers.into()
    })
    .into()
}

fn page(app: &App) -> Element<'_, Message> {
    let controls = row![
        button("Copy all corrected to memory").on_press(Message::CopyAll),
        button(if app.large {
            "Small fixture"
        } else {
            "100k fixture"
        })
        .on_press(Message::SwitchFixture),
        button("Quit").on_press(Message::Quit),
    ]
    .spacing(12);
    container(
        column![
            text("Stet fixture proof").size(27),
            text("Original → correction · Select text; right-click or Shift+F10 for actions.")
                .size(14),
            controls,
            review(app),
            text(&app.status).size(14),
            text(format!(
                "{} · activations: {} · payload: {} bytes",
                app.pump
                    .as_ref()
                    .map(|p| p.status.as_str())
                    .unwrap_or("hotkey pump inactive"),
                app.activations,
                app.copied.len()
            ))
            .size(13),
            scrollable(text(&app.copied).size(14)).height(70),
        ]
        .spacing(14)
        .padding(28),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

type LineHighlights = Vec<Vec<(Range<usize>, bool)>>;

fn line_highlights(rendered: &str, spans: &[(usize, usize, usize, bool)]) -> LineHighlights {
    let mut offset = 0;
    rendered
        .split('\n')
        .map(|line| {
            let result = spans
                .iter()
                .filter_map(|&(_, start, end, removed)| {
                    let left = start.max(offset);
                    let right = end.min(offset + line.len());
                    (left < right).then_some((
                        left.saturating_sub(offset)..right.saturating_sub(offset),
                        removed,
                    ))
                })
                .collect();
            offset += line.len() + 1;
            result
        })
        .collect()
}

struct DiffHighlight {
    lines: LineHighlights,
    line: usize,
}
impl Highlighter for DiffHighlight {
    type Settings = LineHighlights;
    type Highlight = bool;
    type Iterator<'a> = std::vec::IntoIter<(Range<usize>, bool)>;
    fn new(settings: &Self::Settings) -> Self {
        Self {
            lines: settings.clone(),
            line: 0,
        }
    }
    fn update(&mut self, settings: &Self::Settings) {
        self.lines = settings.clone();
        self.line = 0;
    }
    fn change_line(&mut self, line: usize) {
        self.line = line;
    }
    fn highlight_line(&mut self, _: &str) -> Self::Iterator<'_> {
        let spans = self.lines.get(self.line).cloned().unwrap_or_default();
        self.line += 1;
        spans.into_iter()
    }
    fn current_line(&self) -> usize {
        self.line
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use iced::keyboard::{
        Modifiers,
        key::{NativeCode, Physical},
    };

    fn press(key: Key, modifiers: Modifiers, focused: bool) -> text_editor::KeyPress {
        text_editor::KeyPress {
            modified_key: key.clone(),
            key,
            physical_key: Physical::Unidentified(NativeCode::Unidentified),
            modifiers,
            text: None,
            status: if focused {
                text_editor::Status::Focused { is_hovered: false }
            } else {
                text_editor::Status::Active
            },
        }
    }

    #[test]
    fn unicode_correction_hit_testing_uses_byte_offsets() {
        let proof = proof::Proof::new(proof::Fixture::small());
        let (rendered, ranges) = proof.render_review();
        let cafe = rendered.find("café").unwrap();
        assert_eq!(change_at_byte(&ranges, cafe), Some(2));
        assert_eq!(change_at_byte(&ranges, cafe + "caf".len()), Some(2));
        assert_eq!(change_at_byte(&ranges, cafe + "café".len()), None);
        assert_eq!(change_at_byte(&ranges, 0), None);
    }

    #[test]
    fn custom_keys_obey_editor_focus_and_context() {
        for key in [Named::Enter, Named::Escape, Named::F10] {
            for editor in [false, true] {
                assert!(
                    safe_binding(
                        press(Key::Named(key), Modifiers::SHIFT, false),
                        editor,
                        false
                    )
                    .is_none()
                );
            }
        }
        assert!(matches!(
            safe_binding(
                press(Key::Named(Named::Enter), Modifiers::empty(), true),
                true,
                false
            ),
            Some(Binding::Custom(Message::SaveEdit))
        ));
        assert!(matches!(
            safe_binding(
                press(Key::Named(Named::Enter), Modifiers::empty(), true),
                false,
                false
            ),
            Some(Binding::Custom(Message::OpenMenu))
        ));
    }

    #[test]
    fn clipboard_shortcuts_never_reach_native_bindings() {
        for editor in [false, true] {
            for key in ["c", "x", "v"] {
                let binding = safe_binding(
                    press(Key::Character(key.into()), Modifiers::CTRL, true),
                    editor,
                    false,
                );
                if key == "c" && !editor {
                    assert!(matches!(
                        binding,
                        Some(Binding::Custom(Message::CopySelection))
                    ));
                } else {
                    assert!(binding.is_none());
                }
            }
        }
    }

    #[test]
    fn menu_enter_and_navigation_are_contextual() {
        assert!(matches!(
            safe_binding(
                press(Key::Named(Named::Enter), Modifiers::empty(), true),
                false,
                true
            ),
            Some(Binding::Custom(Message::MenuAccept))
        ));
        assert!(matches!(
            safe_binding(
                press(Key::Named(Named::Tab), Modifiers::SHIFT, true),
                false,
                true
            ),
            Some(Binding::Custom(Message::MenuStep(false)))
        ));
        assert!(matches!(menu_action(0), Message::StartEdit));
        assert!(matches!(menu_action(1), Message::Restore));
        assert!(matches!(menu_action(2), Message::CopyChange));
        assert!(matches!(menu_action(3), Message::CloseMenu));
    }

    #[test]
    fn multiline_highlights_preserve_unicode_byte_spans() {
        let result = line_highlights("é\nمرحبا", &[(1, 0, 2, true), (2, 3, 13, false)]);
        assert_eq!(result, vec![vec![(0..2, true)], vec![(0..10, false)]]);
    }

    #[test]
    fn anchor_is_captured_at_open_and_not_followed_by_pointer() {
        let mut app = App::test_app();
        app.spans = vec![(7, 0, 10, true)];
        app.pressed = Some(7);
        app.window_pointer = Some(Point::new(100.0, 150.0));
        let _ = update(&mut app, Message::ReviewRelease);
        assert!(app.menu);
        assert_eq!(app.target, Some(7));
        assert_eq!(app.anchor, Point::new(100.0, 150.0));

        let _ = update(&mut app, Message::PointerWindow(Point::new(200.0, 300.0)));
        assert_eq!(app.anchor, Point::new(100.0, 150.0));
        assert_eq!(app.window_pointer, Some(Point::new(200.0, 300.0)));
        assert!(app.menu, "moving the pointer must not dismiss the popup");
    }

    #[test]
    fn non_target_opens_leave_no_popup() {
        let mut app = App::test_app();
        assert_eq!(app.active, None);

        // OpenMenu with no change under the caret opens nothing
        let _ = update(&mut app, Message::OpenMenu);
        assert!(!app.menu);
        assert_eq!(app.target, None);

        // RightClick with no change under the caret opens nothing
        let _ = update(&mut app, Message::RightClick);
        assert!(!app.menu);
        assert_eq!(app.target, None);

        // The window-space pointer keeps tracking moves either way
        let _ = update(&mut app, Message::PointerWindow(Point::new(80.0, 90.0)));
        assert_eq!(app.window_pointer, Some(Point::new(80.0, 90.0)));
    }

    #[test]
    fn keyboard_open_uses_caret_target_and_last_pointer_anchor() {
        let mut app = App::test_app();
        // Span covering byte 0, where the caret sits in a fresh document
        app.spans = vec![(1, 0, 10, true)];

        // Without any pointer movement the popup falls back to the fixed anchor
        let _ = update(&mut app, Message::OpenMenu);
        assert!(app.menu);
        assert_eq!(app.active, Some(1));
        assert_eq!(app.target, Some(1));
        assert_eq!(app.anchor, KEYBOARD_ANCHOR);

        // After a move, the last window position anchors the popup instead
        app.close_popup();
        app.window_pointer = Some(Point::new(300.0, 400.0));
        let _ = update(&mut app, Message::OpenMenu);
        assert!(app.menu);
        assert_eq!(app.target, Some(1));
        assert_eq!(app.anchor, Point::new(300.0, 400.0));
    }

    #[test]
    fn release_opens_menu_only_for_armed_change() {
        let mut app = App::test_app();
        app.spans = vec![(7, 0, 10, true)];
        app.pressed = Some(7);
        let _ = update(&mut app, Message::ReviewRelease);
        assert!(app.menu);
        assert_eq!(app.active, Some(7));
        assert_eq!(app.target, Some(7));
    }

    #[test]
    fn release_on_mismatched_target_opens_no_ghost_menu() {
        let mut app = App::test_app();
        app.spans = vec![(7, 0, 10, true)];
        app.pressed = Some(9);
        let _ = update(&mut app, Message::ReviewRelease);
        assert!(!app.menu);
        assert_eq!(app.target, None);
        assert_eq!(app.pressed, None);
    }

    #[test]
    fn release_while_menu_open_keeps_menu_and_clears_press() {
        let mut app = App::test_app();
        app.spans = vec![(7, 0, 10, true)];
        app.menu = true;
        app.active = Some(7);
        app.target = Some(7);
        app.pressed = Some(7);
        let _ = update(&mut app, Message::ReviewRelease);
        assert!(app.menu);
        assert_eq!(app.target, Some(7));
        assert_eq!(app.pressed, None);
    }

    #[test]
    fn word_selection_cancels_armed_click() {
        let mut app = App::test_app();
        app.spans = vec![(7, 0, 10, true)];
        app.pressed = Some(7);
        let _ = update(&mut app, Message::Document(Action::SelectWord));
        assert_eq!(app.pressed, None);
        assert!(!app.menu);
    }

    #[test]
    fn click_while_menu_open_closes_it_without_reopening() {
        let mut app = App::test_app();
        app.spans = vec![(7, 0, 10, true)];
        app.pressed = Some(7);
        let _ = update(&mut app, Message::ReviewRelease);
        assert!(app.menu);

        let _ = update(
            &mut app,
            Message::Document(Action::Click(Point::new(4.0, 4.0))),
        );
        assert!(!app.menu, "a click is a deliberate dismissal");
        assert_eq!(app.target, None);
        assert_eq!(app.pressed, None);

        let _ = update(&mut app, Message::ReviewRelease);
        assert!(!app.menu, "the release after that click must not reopen");
    }

    #[test]
    fn word_selection_closes_an_open_popup() {
        let mut app = App::test_app();
        app.spans = vec![(7, 0, 10, true)];
        app.pressed = Some(7);
        let _ = update(&mut app, Message::ReviewRelease);
        assert!(app.menu);

        let _ = update(&mut app, Message::Document(Action::SelectWord));
        assert!(!app.menu);
        assert_eq!(app.target, None);
        assert_eq!(app.pressed, None);
    }

    #[test]
    fn editor_keys_cannot_retarget_an_open_popup() {
        let mut app = App::test_app();
        app.spans = vec![(7, 0, 10, true)];
        app.pressed = Some(7);
        let _ = update(&mut app, Message::ReviewRelease);
        assert_eq!(app.target, Some(7));

        let before = app.document.text();
        let _ = update(
            &mut app,
            Message::Document(Action::Edit(text_editor::Edit::Insert('x'))),
        );
        assert_eq!(app.document.text(), before, "document stays read-only");

        let _ = update(
            &mut app,
            Message::Document(Action::Move(text_editor::Motion::Left)),
        );
        assert_eq!(app.active, Some(7), "motion cannot retarget the popup");
        assert_eq!(app.target, Some(7));
        assert!(app.menu);
    }

    #[test]
    fn leaving_the_editor_disarms_a_pending_click() {
        let mut app = App::test_app();
        app.spans = vec![(7, 0, 10, true)];
        app.pressed = Some(7);
        let _ = update(&mut app, Message::PointerExit);
        assert_eq!(app.pressed, None);
        let _ = update(&mut app, Message::ReviewRelease);
        assert!(!app.menu);
    }

    #[test]
    fn popup_never_covers_the_anchor_and_stays_in_window() {
        let window = Size::new(900.0, 560.0);
        let popup = Size::new(380.0, 250.0);

        // High anchor: placed below it, inside the window
        let placed = popup_position(Point::new(300.0, 160.0), window, popup);
        assert_eq!(placed.x, 300.0);
        assert!(placed.y >= 160.0 + 12.0);
        assert!(placed.y + popup.height <= window.height);

        // Low anchor: flipped above it so the click point stays uncovered
        let placed = popup_position(Point::new(880.0, 350.0), window, popup);
        assert_eq!(placed.x, window.width - popup.width);
        assert!(placed.y + popup.height <= 350.0 - 12.0);
        assert!(placed.y >= 0.0);
    }

    #[test]
    fn popup_stays_inside_a_window_too_short_for_a_gap() {
        let window = Size::new(400.0, 300.0);
        let popup = Size::new(360.0, 284.0);

        // No placement can clear the anchor in this window; the popup stays
        // inside it and is pushed to the edge furthest from the anchor.
        let placed = popup_position(Point::new(200.0, 250.0), window, popup);
        assert_eq!(placed.y, 0.0);
        assert_eq!(placed.x, window.width - popup.width);

        let placed = popup_position(Point::new(200.0, 40.0), window, popup);
        assert_eq!(placed.y, window.height - popup.height);
        assert!(placed.y >= 0.0);
    }
}
