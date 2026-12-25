//! What the screens look like. The same button list is used for drawing and for touches.

use nctrl_protocol::{Button as PadButton, PadState};

use crate::app::{Action, App, Edit, Question, Screen};
use crate::link::PairingState;
use crate::preset::{Source, Target};
use crate::scene::{Align, Area, BOTTOM_WIDTH, Color, Scene, TOP_WIDTH};
use crate::settings::{BUILT_IN, MAX_CUSTOM};

const BACKGROUND: Color = Color(14, 16, 26);
const CARD: Color = Color(30, 34, 50);
const BUTTON: Color = Color(54, 62, 94);
const ACCENT: Color = Color(76, 120, 240);
const TEXT: Color = Color(240, 243, 252);
const DIM: Color = Color(150, 158, 184);
const GOOD: Color = Color(70, 214, 140);
const WARNING: Color = Color(255, 190, 70);
const BAD: Color = Color(235, 80, 88);

const SMALL: u8 = 12;
const NORMAL: u8 = 14;
const LARGE: u8 = 18;

#[derive(Debug)]
pub(crate) struct Button {
    pub area: Area,
    pub label: String,
    /// Shown on the right, with the label moved to the left.
    pub detail: &'static str,
    pub color: Color,
    pub action: Action,
}

fn button(area: (usize, usize, usize, usize), label: impl Into<String>, action: Action) -> Button {
    let (x, y, w, h) = area;
    Button {
        area: Area::new(x, y, w, h),
        label: label.into(),
        detail: "",
        color: BUTTON,
        action,
    }
}

fn selected(button: Button, is_selected: bool) -> Button {
    let color = if is_selected { ACCENT } else { button.color };
    Button { color, ..button }
}

/// Left edge of one of three equal columns, each [`THIRD`] wide.
fn third(column: usize) -> usize {
    8 + 103 * column
}
const THIRD: usize = 98;

pub(crate) fn buttons(app: &App) -> Vec<Button> {
    match &app.screen {
        Screen::Dashboard => dashboard_buttons(app),
        Screen::Presets => preset_buttons(app),
        Screen::Edit(edit) => edit_buttons(edit),
        Screen::PickTarget(edit, source) => target_buttons(edit, *source),
        Screen::Pcs => pc_buttons(app),
        Screen::Pairing => vec![button((8, 194, 304, 38), "Close", Action::Pcs)],
        Screen::Confirm(question) => vec![
            button((8, 120, 148, 56), "No", back_from(*question)),
            button((164, 120, 148, 56), "Yes", Action::Yes(*question)),
        ],
    }
}

fn back_from(question: Question) -> Action {
    match question {
        Question::Exit => Action::Dashboard,
        Question::DeletePreset(_) => Action::Presets,
        Question::ForgetPc(_) => Action::Pcs,
    }
}

fn dashboard_buttons(app: &App) -> Vec<Button> {
    let preset = app.settings.active();
    let menu = |column, y, label, action| button((third(column), y, THIRD, 40), label, action);
    let pad = |column, source| {
        let label = preset.target(source).label(preset.kind);
        button((third(column), 140, THIRD, 92), label, Action::Pad(source))
    };
    vec![
        menu(0, 8, "Presets", Action::Presets),
        menu(1, 8, "PCs", Action::Pcs),
        menu(2, 8, "Exit", Action::Ask(Question::Exit)),
        menu(
            0,
            74,
            if app.top_on { "Top off" } else { "Top on" },
            Action::ToggleTop,
        ),
        menu(1, 74, "Bottom off", Action::ToggleBottom),
        menu(2, 74, "Both off", Action::BothOff),
        pad(0, Source::T1),
        pad(1, Source::T2),
        pad(2, Source::T3),
    ]
}

fn preset_buttons(app: &App) -> Vec<Button> {
    let settings = &app.settings;
    let can_copy = settings.custom_presets.len() < MAX_CUSTOM;
    let mut out = Vec::new();
    for index in 0..settings.preset_count() {
        let y = 6 + 24 * index;
        let use_it = button(
            (8, y, 176, 21),
            settings.preset(index).name,
            Action::UsePreset(index),
        );
        out.push(selected(use_it, index == settings.active_preset));
        match index.checked_sub(BUILT_IN) {
            Some(custom) => {
                out.push(button((189, y, 59, 21), "Edit", Action::EditPreset(index)));
                let delete = Action::Ask(Question::DeletePreset(custom));
                out.push(button((253, y, 59, 21), "Delete", delete));
            }
            None if can_copy => {
                out.push(button(
                    (189, y, 123, 21),
                    "Customise",
                    Action::EditPreset(index),
                ));
            }
            None => {}
        }
    }
    out.push(button((8, 204, 304, 30), "Back", Action::Dashboard));
    out
}

fn edit_buttons(edit: &Edit) -> Vec<Button> {
    let draft = &edit.draft;
    let mut out = vec![
        button((8, 6, 201, 22), draft.name.clone(), Action::Rename),
        button((214, 6, 98, 22), draft.kind.label(), Action::ToggleKind),
    ];
    for (i, source) in Source::ALL.into_iter().enumerate() {
        let (column, row) = (i % 2, i / 2);
        let area = (8 + 154 * column, 32 + 19 * row, 150, 17);
        out.push(Button {
            detail: draft.target(source).label(draft.kind),
            ..button(area, source.label(), Action::Pick(source))
        });
    }
    let sticks = if draft.swap_sticks {
        "Sticks swapped"
    } else {
        "Sticks normal"
    };
    out.extend([
        button((162, 184, 150, 17), sticks, Action::ToggleSticks),
        button((8, 206, 72, 28), "Cancel", Action::Presets),
        button((85, 206, 30, 28), "-", Action::Deadzone(-5)),
        button((205, 206, 30, 28), "+", Action::Deadzone(5)),
        button((240, 206, 72, 28), "Save", Action::SaveEdit),
    ]);
    out
}

fn target_buttons(edit: &Edit, source: Source) -> Vec<Button> {
    let current = edit.draft.target(source);
    let mut out: Vec<_> = Target::ALL
        .into_iter()
        .enumerate()
        .map(|(i, target)| {
            let area = (third(i % 3), 30 + 29 * (i / 3), THIRD, 25);
            let label = match target {
                Target::None => "Nothing",
                _ => target.label(edit.draft.kind),
            };
            selected(
                button(area, label, Action::SetTarget(target)),
                target == current,
            )
        })
        .collect();
    out.push(button((8, 206, 304, 28), "Back", Action::BackToEdit));
    out
}

/// The row of a paired PC.
fn pc_row(index: usize) -> Area {
    Area::new(8, 8 + 35 * index, 304, 31)
}

fn pc_buttons(app: &App) -> Vec<Button> {
    let mut out: Vec<_> = (0..app.settings.pcs.len())
        .map(|i| {
            button(
                (242, pc_row(i).y + 3, 67, 25),
                "Forget",
                Action::Ask(Question::ForgetPc(i)),
            )
        })
        .collect();
    out.push(button(
        (8, 190, 199, 42),
        "Pair a new PC",
        Action::StartPairing,
    ));
    out.push(button((212, 190, 100, 42), "Back", Action::Dashboard));
    out
}

/// A line of text across the bottom screen.
fn line(scene: &mut Scene, y: usize, size: u8, color: Color, text: impl Into<String>) {
    let area = Area::new(8, y, BOTTOM_WIDTH - 16, usize::from(size) + 4);
    scene.text(area, size, color, Align::Center, text);
}

pub(crate) fn bottom(app: &App) -> Scene {
    let mut scene = Scene::new(BACKGROUND);
    match &app.screen {
        Screen::Dashboard => {
            line(
                &mut scene,
                54,
                SMALL,
                DIM,
                "Screens (touch a dark one to wake)",
            );
            line(&mut scene, 121, SMALL, DIM, "Extra gamepad buttons");
        }
        Screen::Edit(edit) => {
            let area = Area::new(115, 206, 90, 28);
            let deadzone = format!("Dead zone {}%", edit.draft.deadzone);
            scene.text(area, SMALL, TEXT, Align::Center, deadzone);
        }
        Screen::PickTarget(_, source) => {
            let title = format!("{} should press:", source.label());
            line(&mut scene, 6, NORMAL, TEXT, title);
        }
        Screen::Pcs => {
            let connected = app.link.connected_to();
            for (i, pc) in app.settings.pcs.iter().enumerate() {
                let row = pc_row(i);
                scene.fill(row, 8, CARD);
                let color = match connected == Some(pc.host_id()) {
                    true => GOOD,
                    false => TEXT,
                };
                let area = Area::new(row.x + 12, row.y, 215, row.h);
                scene.text(area, NORMAL, color, Align::Left, pc.name.as_str());
            }
            if app.settings.pcs.is_empty() {
                line(&mut scene, 85, LARGE, DIM, "No PC paired yet");
            }
        }
        Screen::Pairing => pairing(app, &mut scene),
        Screen::Confirm(question) => {
            let text = match question {
                Question::Exit => "Close nctrl?".into(),
                Question::DeletePreset(i) => {
                    format!("Delete \"{}\"?", app.settings.preset(BUILT_IN + i).name)
                }
                Question::ForgetPc(i) => format!("Forget {}?", app.settings.pcs[*i].name),
            };
            line(&mut scene, 68, LARGE, TEXT, text);
        }
        Screen::Presets => {}
    }
    for b in buttons(app) {
        scene.fill(b.area, 8, b.color);
        if b.detail.is_empty() {
            let area = b.area.padded(4);
            scene.text(area, NORMAL, TEXT, Align::Center, b.label);
        } else {
            let area = b.area.padded(8);
            scene.text(area, SMALL, DIM, Align::Left, b.label);
            scene.text(area, SMALL, TEXT, Align::Right, b.detail);
        }
    }
    scene
}

fn pairing(app: &App, scene: &mut Scene) {
    match app.link.pairing() {
        Some(PairingState::Waiting {
            code,
            until,
            wrong_codes,
        }) => {
            let ip = app
                .status
                .ip
                .map_or("<no Wi-Fi>".into(), |ip| ip.to_string());
            line(scene, 10, NORMAL, DIM, "On your PC, run");
            line(scene, 30, LARGE, TEXT, format!("nctrl pair {ip}"));
            line(scene, 62, NORMAL, DIM, "and type this code:");
            scene.fill(Area::new(60, 84, 200, 54), 12, CARD);
            let (first, last) = code.split_at(3);
            line(scene, 89, 40, GOOD, format!("{first} {last}"));
            let left = until.saturating_sub(app.now) / 1_000_000;
            line(scene, 144, SMALL, DIM, format!("{left} seconds left"));
            if *wrong_codes > 0 {
                let text = "Wrong code entered. Use the new one above.";
                line(scene, 166, NORMAL, BAD, text);
            }
        }
        Some(PairingState::Paired { name }) => {
            line(scene, 65, NORMAL, DIM, "Paired with");
            line(scene, 88, LARGE, GOOD, name.as_str());
        }
        Some(PairingState::TooManyAttempts) => {
            line(scene, 70, LARGE, BAD, "Too many wrong codes");
            line(scene, 98, NORMAL, DIM, "Someone may be guessing.");
        }
        None => line(scene, 80, LARGE, WARNING, "The code has expired"),
    }
}

pub(crate) fn top(app: &App) -> Scene {
    let mut scene = Scene::new(BACKGROUND);
    header(app, &mut scene);
    scene.fill(Area::new(8, 34, 384, 120), 10, CARD);
    connection(app, &mut scene);
    scene.fill(Area::new(8, 162, 384, 70), 10, CARD);
    gamepad(app, &mut scene);
    if let Some(notice) = &app.notice {
        let area = Area::new(8, 212, 384, 24);
        scene.fill(area, 8, BAD);
        scene.text(area.padded(8), SMALL, TEXT, Align::Left, notice.as_str());
    }
    scene
}

fn header(app: &App, scene: &mut Scene) {
    let area = Area::new(16, 4, TOP_WIDTH - 32, 26);
    let title = concat!("nctrl ", env!("CARGO_PKG_VERSION"));
    scene.text(area, NORMAL, DIM, Align::Left, title);
    let (color, ip) = match app.status.ip {
        Some(ip) => (TEXT, ip.to_string()),
        None => (BAD, "no Wi-Fi".into()),
    };
    scene.text(area, NORMAL, color, Align::Center, ip);

    let battery = usize::from(app.status.battery.min(100));
    let (color, prefix) = match battery {
        _ if app.status.charging => (GOOD, "Charging "),
        0..=20 => (BAD, ""),
        _ => (TEXT, ""),
    };
    let label = Area::new(250, 4, 102, 26);
    let text = format!("{prefix}{battery}%");
    scene.text(label, NORMAL, color, Align::Right, text);
    scene.fill(Area::new(358, 10, 26, 14), 3, DIM);
    scene.fill(Area::new(384, 14, 2, 6), 0, DIM);
    scene.fill(Area::new(360, 12, 22, 10), 2, BACKGROUND);
    scene.fill(Area::new(361, 13, battery.div_ceil(5), 8), 1, color);
}

fn connection(app: &App, scene: &mut Scene) {
    let Some(stats) = app.link.stats() else {
        let (title, hint) = if app.settings.pcs.is_empty() {
            ("No PC paired yet", "Tap PCs on the touch screen")
        } else {
            ("Waiting for your PC", "Run nctrl on it")
        };
        let row = |y, h| Area::new(16, y, 368, h);
        scene.text(row(66, 26), LARGE, WARNING, Align::Center, title);
        scene.text(row(94, 20), NORMAL, DIM, Align::Center, hint);
        return;
    };

    let connected = app.link.connected_to();
    let pc = app
        .settings
        .pcs
        .iter()
        .find(|pc| Some(pc.host_id()) == connected);
    scene.fill(Area::new(20, 45, 10, 10), 5, GOOD);
    let name = pc.map_or("", |pc| &pc.name);
    scene.text(Area::new(38, 40, 220, 20), NORMAL, TEXT, Align::Left, name);
    let (color, text) = match stats.pad_ready {
        true => (GOOD, "Gamepad ready"),
        false => (WARNING, "Gamepad starting"),
    };
    scene.text(
        Area::new(262, 40, 118, 20),
        SMALL,
        color,
        Align::Right,
        text,
    );

    let ms = |us: u32| f64::from(us) / 1000.0;
    let row = |y, h| Area::new(20, y, 112, h);
    scene.text(row(64, 14), SMALL, DIM, Align::Left, "Round trip");
    let (color, text) = match stats.latency {
        Some(latency) => (latency_color(latency), format!("{:.1} ms", ms(latency))),
        None => (DIM, "...".into()),
    };
    scene.text(row(80, 28), 26, color, Align::Left, text);
    let worst = format!("Worst {:.1} ms", ms(stats.worst));
    scene.text(row(112, 14), SMALL, DIM, Align::Left, worst);
    let color = if stats.loss >= 2.0 { WARNING } else { DIM };
    let loss = format!("{:.1}% lost", stats.loss);
    scene.text(row(130, 14), SMALL, color, Align::Left, loss);

    graph(app, scene);
}

fn latency_color(us: u32) -> Color {
    match us {
        0..15_000 => GOOD,
        15_000..40_000 => WARNING,
        _ => BAD,
    }
}

/// One pixel column per measurement, the newest on the right.
fn graph(app: &App, scene: &mut Scene) {
    /// The scale grows in these steps, so that it does not jump around.
    const STEP: u32 = 20_000;
    let area = Area::new(138, 64, crate::link::HISTORY, 80);
    scene.fill(area, 0, BACKGROUND);
    let history = app.link.history();
    let scale = history
        .iter()
        .max()
        .map_or(STEP, |worst| worst.div_ceil(STEP).max(1) * STEP);
    let first = area.x + area.w - history.len();
    for (i, rtt) in history.iter().enumerate() {
        let height = (u64::from(*rtt) * area.h as u64 / u64::from(scale)).max(1) as usize;
        let bar = Area::new(first + i, area.y + area.h - height, 1, height);
        scene.fill(bar, 0, latency_color(*rtt));
    }
    scene.fill(Area::new(area.x, area.y + area.h / 2, area.w, 1), 0, BUTTON);
    let label = Area::new(area.x + 4, area.y + 2, 80, 14);
    let text = format!("{} ms", scale / 1000);
    scene.text(label, SMALL, DIM, Align::Left, text);
}

fn gamepad(app: &App, scene: &mut Scene) {
    let pad = &app.pad;
    for (x, stick) in [(18, (pad.lx, pad.ly)), (80, (pad.rx, pad.ry))] {
        const SIZE: usize = 54;
        const KNOB: usize = 22;
        scene.fill(Area::new(x, 170, SIZE, SIZE), SIZE / 2, BACKGROUND);
        let offset = |axis: i16| {
            let travel = (SIZE - KNOB) as i32;
            ((i32::from(axis) + 32768) * travel / 65535) as usize
        };
        let color = if stick == (0, 0) { BUTTON } else { ACCENT };
        let knob = Area::new(x + offset(stick.0), 170 + offset(stick.1), KNOB, KNOB);
        scene.fill(knob, KNOB / 2, color);
    }

    let preset = app.settings.active();
    let row = |y| Area::new(150, y, 230, 20);
    let kind = preset.kind.label();
    let name = match preset.name == kind {
        true => preset.name,
        false => format!("{} ({kind})", preset.name),
    };
    scene.text(row(172), SMALL, DIM, Align::Left, name);
    let pressed: Vec<&str> = Target::ALL
        .into_iter()
        .filter(|t| target_is_active(*t, pad))
        .map(|t| t.label(preset.kind))
        .collect();
    let (color, text) = match pressed.is_empty() {
        true => (DIM, "Nothing pressed".into()),
        false => (TEXT, pressed.join("  ")),
    };
    scene.text(row(196), LARGE, color, Align::Left, text);
}

fn target_is_active(target: Target, pad: &PadState) -> bool {
    let button = match target {
        Target::None => return false,
        Target::L2 => return pad.l2 > 0,
        Target::R2 => return pad.r2 > 0,
        Target::South => PadButton::South,
        Target::East => PadButton::East,
        Target::West => PadButton::West,
        Target::North => PadButton::North,
        Target::L1 => PadButton::L1,
        Target::R1 => PadButton::R1,
        Target::L3 => PadButton::L3,
        Target::R3 => PadButton::R3,
        Target::Select => PadButton::Select,
        Target::Start => PadButton::Start,
        Target::Guide => PadButton::Guide,
        Target::Up => PadButton::Up,
        Target::Down => PadButton::Down,
        Target::Left => PadButton::Left,
        Target::Right => PadButton::Right,
    };
    pad.is_pressed(button)
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;
    use crate::Painter;
    use crate::app::{Effect, Status};
    use crate::preset::{Kind, RawInput};
    use crate::scene::{HEIGHT, Shape};
    use crate::settings::Settings;

    /// Taps the button with this label, then lets go.
    fn tap(app: &mut App, label: &str) {
        let found = buttons(app).into_iter().find(|b| b.label == label);
        let area = found
            .unwrap_or_else(|| panic!("no {label:?} on {:?}", app.screen))
            .area;
        let point = ((area.x + 4) as u16, (area.y + 4) as u16);
        app.frame(
            &RawInput {
                touch: Some(point),
                ..Default::default()
            },
            app.now,
        );
        app.frame(&RawInput::default(), app.now);
    }

    fn contains(scene: &Scene, text: &str) -> bool {
        scene.texts().any(|line| line.contains(text))
    }

    fn saved(app: &mut App) -> Settings {
        let effects = app.take_effects();
        let json = effects.iter().rev().find_map(|e| match e {
            Effect::Save(json) => Some(json),
            _ => None,
        });
        Settings::from_json(json.expect("nothing was saved")).unwrap()
    }

    fn full_app() -> App {
        let mut settings = Settings::default();
        for i in 0..MAX_CUSTOM {
            let mut preset = settings.preset(i % 2);
            preset.name = "M".repeat(crate::preset::MAX_NAME);
            settings.custom_presets.push(preset);
        }
        for i in 0..crate::settings::MAX_PCS as u8 {
            let key = nctrl_protocol::PairKey([i; 32]);
            settings.add_pc(crate::PairedPc::new("W".repeat(24), [i; 8], key));
        }
        App::new(settings, None)
    }

    fn all_screens(app: &App) -> [Screen; 7] {
        let edit = Edit {
            index: Some(0),
            draft: app.settings.preset(1),
        };
        [
            Screen::Dashboard,
            Screen::Presets,
            Screen::Edit(edit.clone()),
            Screen::PickTarget(edit, Source::A),
            Screen::Pcs,
            Screen::Pairing,
            Screen::Confirm(Question::Exit),
        ]
    }

    #[test]
    fn buttons_fit_and_never_overlap() {
        let mut app = full_app();
        for screen in all_screens(&app) {
            app.screen = screen;
            let mut used = vec![false; BOTTOM_WIDTH * HEIGHT];
            for b in buttons(&app) {
                assert!(b.area.x + b.area.w <= BOTTOM_WIDTH, "{b:?}");
                for y in b.area.y..b.area.y + b.area.h {
                    for x in b.area.x..b.area.x + b.area.w {
                        let used = &mut used[y * BOTTOM_WIDTH + x];
                        assert!(!*used, "{b:?} overlaps on {:?}", app.screen);
                        *used = true;
                    }
                }
            }
        }
    }

    /// Only names chosen by the player may be shortened.
    #[test]
    fn texts_fit() {
        let mut app = full_app();
        app.set_status(Status {
            ip: Some(Ipv4Addr::new(192, 168, 100, 200)),
            battery: 100,
            charging: true,
        });
        let mut painter = Painter::default();
        for screen in all_screens(&app) {
            app.screen = screen;
            if app.screen == Screen::Pairing {
                app.link.start_pairing(0);
            }
            for scene in [app.draw_top(), app.draw_bottom()] {
                for shape in scene.shapes {
                    if let Shape::Text {
                        area, size, text, ..
                    } = shape
                    {
                        let is_name = text.contains("MMM") || text.contains("WWW");
                        let fits = painter.shorten(&text, size, area.w) == text;
                        assert!(is_name || fits, "{text:?} on {:?}", app.screen);
                    }
                }
            }
        }
    }

    #[test]
    fn a_customised_preset_is_saved_and_used() {
        let mut app = App::new(Settings::default(), None);
        tap(&mut app, "Presets");
        tap(&mut app, "Customise");
        tap(&mut app, "A");
        tap(&mut app, "RT");
        tap(&mut app, "Xbox");
        tap(&mut app, "+");
        tap(&mut app, "Xbox 1");
        assert_eq!(app.take_effects(), [Effect::AskName("Xbox 1".into())]);
        app.rename("  Racing\n ");
        tap(&mut app, "Save");

        let settings = saved(&mut app);
        assert_eq!(settings.active_preset, BUILT_IN);
        let preset = settings.active();
        assert_eq!(
            (preset.name.as_str(), preset.kind),
            ("Racing", Kind::DualShock)
        );
        assert_eq!(preset.target(Source::A), Target::R2);
        assert_eq!(preset.deadzone, 15);

        tap(&mut app, "Delete");
        tap(&mut app, "Yes");
        assert_eq!(saved(&mut app), Settings::default());
    }

    #[test]
    fn cancelling_an_edit_changes_nothing() {
        let mut app = App::new(Settings::default(), None);
        tap(&mut app, "Presets");
        tap(&mut app, "Customise");
        tap(&mut app, "Sticks normal");
        tap(&mut app, "Cancel");
        assert_eq!(app.settings, Settings::default());
        assert_eq!(app.take_effects(), []);
    }

    #[test]
    fn touching_a_dark_screen_only_wakes_it() {
        let mut app = App::new(Settings::default(), None);
        tap(&mut app, "Both off");
        assert_eq!(
            app.take_effects(),
            [Effect::Backlight {
                top: false,
                bottom: false
            }]
        );
        tap(&mut app, "Exit");
        assert_eq!(
            app.take_effects(),
            [Effect::Backlight {
                top: true,
                bottom: true
            }]
        );
        assert_eq!(app.screen, Screen::Dashboard);
    }

    #[test]
    fn touch_pads_work_while_held_and_buttons_work_in_menus() {
        let mut app = App::new(Settings::default(), None);
        let mut input = RawInput {
            touch: Some((150, 200)),
            ..Default::default()
        };
        input.press(Source::B);
        for _ in 0..3 {
            app.frame(&input, 0);
            assert!(app.pad.is_pressed(PadButton::Guide) && app.pad.is_pressed(PadButton::South));
        }
        assert!(contains(&app.draw_top(), "A  Guide"));
        input.touch = None;
        app.frame(&input, 0);
        tap(&mut app, "PCs");
        app.frame(&input, 0);
        assert!(app.pad.is_pressed(PadButton::South) && !app.pad.is_pressed(PadButton::Guide));
    }

    #[test]
    fn the_ip_is_always_visible() {
        let mut app = full_app();
        assert!(contains(&app.draw_top(), "no Wi-Fi"));
        let ip = Some(Ipv4Addr::new(192, 168, 100, 200));
        app.set_status(Status {
            ip,
            battery: 87,
            charging: true,
        });
        assert!(contains(&app.draw_top(), "192.168.100.200"));
        assert!(contains(&app.draw_top(), "87%"));
        tap(&mut app, "PCs");
        tap(&mut app, "Pair a new PC");
        assert!(contains(&app.draw_top(), "192.168.100.200"));
        assert!(contains(&app.draw_bottom(), "nctrl pair 192.168.100.200"));
    }

    #[test]
    fn forgetting_a_pc_and_leaving_ask_first() {
        let mut app = full_app();
        tap(&mut app, "PCs");
        tap(&mut app, "Forget");
        tap(&mut app, "No");
        assert_eq!(app.settings.pcs.len(), crate::settings::MAX_PCS);
        tap(&mut app, "Forget");
        tap(&mut app, "Yes");
        assert_eq!(saved(&mut app).pcs.len(), crate::settings::MAX_PCS - 1);
        tap(&mut app, "Back");
        tap(&mut app, "Exit");
        tap(&mut app, "Yes");
        assert_eq!(app.take_effects(), [Effect::Exit]);
    }
}
