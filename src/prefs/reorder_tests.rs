//! Drive the same rows and ScrollArea as the preferences UI with real egui input events.
use super::{actions, Prefs, Section};
use crate::model::{ActionId, Settings};
use egui::{pos2, vec2, Context, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect};

struct View {
    ctx: Context,
    prefs: Prefs,
    settings: Settings,
    rows: Vec<(ActionId, Rect)>,
    clip: Rect,
    offset: f32,
    height: f32,
    time: f64,
    changes: usize,
}

impl View {
    fn new(height: f32) -> Self {
        let mut s = Self {
            ctx: Context::default(),
            prefs: Prefs::default(),
            settings: Settings::fresh(),
            rows: vec![],
            clip: Rect::NOTHING,
            offset: 0.0,
            height,
            time: 0.0,
            changes: 0,
        };
        s.frame(vec![], true);
        s.frame(vec![], true);
        s
    }

    fn frame(&mut self, events: Vec<Event>, focused: bool) {
        self.time += 1.0 / 60.0;
        let mut changed = false;
        let mut output = self.ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480.0, self.height))),
                time: Some(self.time),
                focused,
                events,
                ..Default::default()
            },
            |ui| {
                // Same Escape priority as the root: cancel an uncommitted drag before dismissal.
                if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                    self.prefs.cancel_reorder();
                }
                ui.add_space(36.0);
                let scroll = self.prefs.page_scroll(ui, Section::Actions).show(ui, |ui| {
                    self.clip = ui.clip_rect();
                    ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                    let scope = ui.scope_id().with("float-command-list");
                    let pal = crate::theme::main_palette(ui.ctx());
                    changed |= actions(ui, &mut self.prefs, &mut self.settings, &pal);
                    self.rows = ActionId::ALL
                        .into_iter()
                        .map(|id| {
                            (
                                id,
                                ui.ctx()
                                    .read_response(scope.with(id.english()))
                                    .expect("actual row interaction")
                                    .rect,
                            )
                        })
                        .collect();
                    // There's another section below. Edge scrolling should never wander into it.
                    ui.add_space(460.0);
                });
                self.offset = scroll.state.clamped_offset().y;
            },
        );
        output.textures_delta.clear();
        self.changes += usize::from(changed);
    }

    fn row(&self, id: ActionId) -> Rect {
        self.rows.iter().find(|(k, _)| *k == id).unwrap().1
    }
    fn press(&mut self, p: Pos2) {
        self.frame(vec![Event::PointerMoved(p), button(p, true)], true);
    }
    fn drag(&mut self, p: Pos2) {
        self.frame(vec![Event::PointerMoved(p)], true);
    }
    fn release(&mut self, p: Pos2) {
        self.frame(vec![Event::PointerMoved(p), button(p, false)], true);
        self.frame(vec![], true);
    }
}
fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}
fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

#[test]
fn drag_last_to_first_then_back_commits_once_preserving_neighbors_and_switches() {
    let mut s = View::new(700.0);
    s.settings.actions.last_mut().unwrap().enabled = false;
    let before = s.settings.ordered_actions();
    let mut expected = before.clone();
    let last = expected.pop().unwrap();
    expected.insert(0, last);
    let first = before[0].0;
    let grip = s.row(last.0).left_center() + vec2(10.0, 0.0);
    let start = pos2(grip.x, s.row(first).top() + 2.0);
    s.press(grip);
    s.drag(grip - vec2(0.0, 10.0));
    s.drag(start);
    assert_eq!(s.prefs.dragging_action, Some(last.0));
    assert_eq!(
        s.settings.ordered_actions(),
        before,
        "never write provisional order"
    );
    assert_eq!(s.changes, 0);
    s.release(start);
    assert!(s.prefs.dragging_action.is_none());
    assert_eq!(s.changes, 1);
    assert_eq!(s.settings.ordered_actions(), expected);
    assert_eq!(s.prefs.selected_action, Some(last.0));
    let persisted: Settings =
        serde_json::from_slice(&serde_json::to_vec(&s.settings).unwrap()).unwrap();
    assert_eq!(persisted.ordered_actions(), expected);
    // The label itself is also a handle. The last gap inserts after the last row.
    let name = s.row(last.0).left_center() + vec2(62.0, 0.0);
    let bottom = pos2(name.x, s.row(before[before.len() - 2].0).bottom() - 1.0);
    s.press(name);
    s.drag(bottom);
    s.release(bottom);
    assert_eq!(s.settings.ordered_actions(), before);
    assert_eq!(s.changes, 2);
}

#[test]
fn drag_cancel_noop_focus_loss_and_outside_switch_never_commit() {
    for how in [
        "same-gap",
        "escape",
        "outside",
        "switch",
        "blur",
        "pointer-gone",
    ] {
        let mut s = View::new(700.0);
        let before = s.settings.ordered_actions();
        let from = s.row(ActionId::Lookup).left_center() + vec2(10.0, 0.0);
        let to = pos2(from.x, s.row(ActionId::Search).top() + 1.0);
        s.press(from);
        s.drag(to);
        assert_eq!(s.prefs.dragging_action, Some(ActionId::Lookup));
        let drop = match how {
            "escape" => {
                s.frame(vec![key(Key::Escape, Modifiers::NONE)], true);
                to
            }
            "outside" => pos2(from.x, s.row(before.last().unwrap().0).bottom() + 22.0),
            "switch" => pos2(s.clip.right() - 12.0, to.y),
            "blur" => {
                s.frame(vec![Event::WindowFocused(false)], false);
                to
            }
            "pointer-gone" => {
                s.frame(vec![Event::PointerGone], true);
                to
            }
            _ => from - vec2(0.0, 4.0),
        };
        s.release(drop);
        assert_eq!(s.settings.ordered_actions(), before, "{how}");
        assert_eq!(s.changes, 0, "{how}");
        assert!(s.prefs.dragging_action.is_none());
    }
}

#[test]
fn edge_hold_scrolls_to_both_ends_without_wheel_or_scrolling_past_commands() {
    let mut s = View::new(210.0);
    let before = s.settings.ordered_actions();
    let id = before[0].0;
    let grip = s.row(id).left_center() + vec2(10.0, 0.0);
    let low = pos2(grip.x, s.clip.bottom() - 3.0);
    s.press(grip);
    s.drag(low);
    for _ in 0..100 {
        s.frame(vec![], true);
    }
    assert!(s.offset > 90.0, "edge hold actually scrolls: {}", s.offset);
    let last = s.row(before.last().unwrap().0);
    assert!(
        (last.bottom() - s.clip.bottom()).abs() <= 6.0,
        "stop at last command: {last:?}, {:?}",
        s.clip
    );
    assert_eq!(s.changes, 0);
    s.release(low);
    assert_eq!(s.settings.actions.last().unwrap().id, id);
    let source = s.row(id).left_center() + vec2(10.0, 0.0);
    let high = pos2(source.x, s.clip.top() + 3.0);
    s.press(source);
    s.drag(high);
    for _ in 0..100 {
        s.frame(vec![], true);
    }
    assert!((s.row(before[1].0).top() - s.clip.top()).abs() <= 6.0);
    s.release(high);
    assert_eq!(s.settings.ordered_actions(), before);
    assert_eq!(s.changes, 2);
}

#[test]
fn option_arrows_move_the_focused_record_without_toggling_it() {
    let mut s = View::new(700.0);
    let p = s.row(ActionId::Copy).left_center() + vec2(60.0, 0.0);
    s.press(p);
    s.release(p);
    let before = s.settings.ordered_actions();
    s.frame(vec![key(Key::ArrowUp, Modifiers::ALT)], true);
    assert_eq!(s.settings.actions[2].id, ActionId::Copy);
    assert_eq!(s.prefs.selected_action, Some(ActionId::Copy));
    s.frame(vec![key(Key::ArrowDown, Modifiers::ALT)], true);
    assert_eq!(s.settings.ordered_actions(), before);
    assert_eq!(s.changes, 2);
}
