//! What the screens look like. The same button list is used for drawing and for touches.

use nctrl_protocol::Button as PadButton;

use crate::app::{Action, App, Edit, Question, Screen};
use crate::grid::{Area, BOTTOM, Grid, Style, TOP};
use crate::link::PairingState;
use crate::preset::{Source, Target};
use crate::settings::{BUILT_IN, MAX_CUSTOM};

pub(crate) struct Button {
    pub area: Area,
    pub label: String,
    pub style: Style,
    pub action: Action,
}

fn button(area: (usize, usize, usize, usize), label: impl Into<String>, action: Action) -> Button {
    let (x, y, w, h) = area;
    Button {
        area: Area::new(x, y, w, h),
        label: label.into(),
        style: Style::Button,
        action,
    }
}

fn selected(button: Button, is_selected: bool) -> Button {
    let style = if is_selected {
        Style::Selected
    } else {
        button.style
    };
    Button { style, ..button }
}

pub(crate) fn buttons(app: &App) -> Vec<Button> {
    match &app.screen {
        Screen::Dashboard => dashboard_buttons(app),
        Screen::Presets => preset_buttons(app),
        Screen::Edit(edit) => edit_buttons(edit),
        Screen::PickTarget(edit, source) => target_buttons(edit, *source),
        Screen::Pcs => pc_buttons(app),
        Screen::Pairing => vec![button((1, 25, 38, 4), "Close", Action::Pcs)],
        Screen::Confirm(question) => vec![
            button((1, 14, 18, 6), "No", back_from(*question)),
            button((21, 14, 18, 6), "Yes", Action::Yes(*question)),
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
    let pad = |x, w, source| {
        let label = preset.target(source).label(preset.kind);
        button((x, 19, w, 10), label, Action::Pad(source))
    };
    vec![
        button((1, 1, 12, 5), "Presets", Action::Presets),
        button((14, 1, 12, 5), "PCs", Action::Pcs),
        button((27, 1, 12, 5), "Exit", Action::Ask(Question::Exit)),
        button(
            (1, 9, 12, 5),
            if app.top_on { "Top off" } else { "Top on" },
            Action::ToggleTop,
        ),
        button((14, 9, 12, 5), "Bottom off", Action::ToggleBottom),
        button((27, 9, 12, 5), "Both off", Action::BothOff),
        pad(1, 12, Source::T1),
        pad(14, 12, Source::T2),
        pad(27, 12, Source::T3),
    ]
}

fn preset_buttons(app: &App) -> Vec<Button> {
    let settings = &app.settings;
    let can_copy = settings.custom_presets.len() < MAX_CUSTOM;
    let mut out = Vec::new();
    for index in 0..settings.preset_count() {
        let y = 1 + 3 * index;
        let use_it = button(
            (1, y, 22, 2),
            settings.preset(index).name,
            Action::UsePreset(index),
        );
        out.push(selected(use_it, index == settings.active_preset));
        match index.checked_sub(BUILT_IN) {
            Some(custom) => {
                out.push(button((24, y, 7, 2), "Edit", Action::EditPreset(index)));
                let delete = Action::Ask(Question::DeletePreset(custom));
                out.push(button((32, y, 7, 2), "Delete", delete));
            }
            None if can_copy => {
                out.push(button(
                    (24, y, 15, 2),
                    "Customise",
                    Action::EditPreset(index),
                ));
            }
            None => {}
        }
    }
    out.push(button((1, 26, 38, 3), "Back", Action::Dashboard));
    out
}

fn edit_buttons(edit: &Edit) -> Vec<Button> {
    let draft = &edit.draft;
    let mut out = vec![
        button((1, 1, 25, 2), draft.name.clone(), Action::Rename),
        button((27, 1, 12, 2), draft.kind.label(), Action::ToggleKind),
    ];
    for (i, source) in Source::ALL.into_iter().enumerate() {
        let (column, row) = (i % 2, i / 2);
        let label = format!(
            "{:<8}{:<10}",
            source.label(),
            draft.target(source).label(draft.kind)
        );
        out.push(button(
            (1 + 20 * column, 4 + 2 * row, 18, 1),
            label,
            Action::Pick(source),
        ));
    }
    let sticks = if draft.swap_sticks {
        "Sticks swapped"
    } else {
        "Sticks normal"
    };
    out.extend([
        button((21, 20, 18, 1), sticks, Action::ToggleSticks),
        button((21, 22, 4, 2), "-", Action::Deadzone(-5)),
        button((35, 22, 4, 2), "+", Action::Deadzone(5)),
        button((1, 25, 18, 4), "Cancel", Action::Presets),
        button((21, 25, 18, 4), "Save", Action::SaveEdit),
    ]);
    out
}

fn target_buttons(edit: &Edit, source: Source) -> Vec<Button> {
    let current = edit.draft.target(source);
    let mut out: Vec<_> = Target::ALL
        .into_iter()
        .enumerate()
        .map(|(i, target)| {
            let area = (1 + 13 * (i % 3), 3 + 4 * (i / 3), 12, 3);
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
    out.push(button((1, 27, 38, 2), "Back", Action::BackToEdit));
    out
}

fn pc_buttons(app: &App) -> Vec<Button> {
    let mut out: Vec<_> = (0..app.settings.pcs.len())
        .map(|i| {
            button(
                (29, 2 + 4 * i, 10, 3),
                "Forget",
                Action::Ask(Question::ForgetPc(i)),
            )
        })
        .collect();
    out.push(button(
        (1, 24, 24, 5),
        "Pair a new PC",
        Action::StartPairing,
    ));
    out.push(button((27, 24, 12, 5), "Back", Action::Dashboard));
    out
}

pub(crate) fn bottom(app: &App) -> Grid {
    let mut grid = Grid::new(BOTTOM);
    for b in buttons(app) {
        grid.button(b.area, b.style, &b.label);
    }
    match &app.screen {
        Screen::Dashboard => {
            grid.text(1, 7, Style::Dim, "Screens (tap a dark screen to wake)");
            grid.text(1, 17, Style::Dim, "Touch 1      Touch 2      Touch 3");
        }
        Screen::Edit(edit) => {
            let deadzone = format!("Dead {:>2}%", edit.draft.deadzone);
            grid.text(26, 22, Style::Normal, &deadzone);
        }
        Screen::PickTarget(_, source) => {
            grid.text(
                1,
                1,
                Style::Title,
                &format!("{} should press:", source.label()),
            );
        }
        Screen::Pcs => {
            let connected = app.link.connected_to();
            for (i, pc) in app.settings.pcs.iter().enumerate() {
                let style = match connected == Some(pc.host_id()) {
                    true => Style::Good,
                    false => Style::Normal,
                };
                grid.text(1, 3 + 4 * i, style, &pc.name);
            }
            if app.settings.pcs.is_empty() {
                grid.centered(10, Style::Dim, "No PC paired yet");
            }
        }
        Screen::Pairing => pairing(app, &mut grid),
        Screen::Confirm(question) => {
            let text = match question {
                Question::Exit => "Close nctrl?".into(),
                Question::DeletePreset(i) => {
                    format!("Delete \"{}\"?", app.settings.preset(BUILT_IN + i).name)
                }
                Question::ForgetPc(i) => format!("Forget {}?", app.settings.pcs[*i].name),
            };
            grid.centered(9, Style::Title, &text);
        }
        Screen::Presets => {}
    }
    grid
}

fn pairing(app: &App, grid: &mut Grid) {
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
            grid.centered(3, Style::Normal, "On your PC, run");
            grid.centered(5, Style::Title, &format!("nctrl pair {ip}"));
            grid.centered(8, Style::Normal, "and type this code:");
            let spaced: Vec<String> = code.chars().map(String::from).collect();
            grid.centered(12, Style::Good, &spaced.join(" "));
            let left = until.saturating_sub(app.now) / 1_000_000;
            grid.centered(16, Style::Dim, &format!("{left} seconds left"));
            if *wrong_codes > 0 {
                grid.centered(19, Style::Bad, "Wrong code entered.");
                grid.centered(20, Style::Bad, "Use the new one above.");
            }
        }
        Some(PairingState::Paired { name }) => {
            grid.centered(10, Style::Good, "Paired with");
            grid.centered(12, Style::Good, name);
        }
        Some(PairingState::TooManyAttempts) => {
            grid.centered(10, Style::Bad, "Too many wrong codes.");
            grid.centered(12, Style::Normal, "Someone may be guessing.");
        }
        None => grid.centered(10, Style::Warning, "The code has expired."),
    }
}

pub(crate) fn top(app: &App) -> Grid {
    let mut grid = Grid::new(TOP);
    let mut row = |y, label: &str, style, value: &str| {
        grid.text(2, y, Style::Dim, label);
        grid.text(16, y, style, value);
    };

    match app.status.ip {
        Some(ip) => row(4, "IP address", Style::Title, &ip.to_string()),
        None => row(4, "IP address", Style::Bad, "no Wi-Fi connection"),
    }
    let charging = if app.status.charging { " charging" } else { "" };
    let battery_style = if app.status.battery <= 1 {
        Style::Bad
    } else {
        Style::Normal
    };
    row(
        6,
        "Battery",
        battery_style,
        &format!("{}/5{charging}", app.status.battery),
    );

    let preset = app.settings.active();
    row(
        8,
        "Preset",
        Style::Normal,
        &format!("{} ({})", preset.name, preset.kind.label()),
    );

    match app.link.stats() {
        Some(stats) => {
            let connected = app.link.connected_to();
            let pc = app
                .settings
                .pcs
                .iter()
                .find(|pc| Some(pc.host_id()) == connected);
            row(
                11,
                "Connected to",
                Style::Good,
                pc.map_or("", |pc| &pc.name),
            );
            let gamepad = match stats.pad_ready {
                true => (Style::Good, "ready"),
                false => (Style::Warning, "starting"),
            };
            row(13, "Gamepad", gamepad.0, gamepad.1);
            let ms = |us: u32| f64::from(us) / 1000.0;
            match stats.latency {
                Some(latency) => {
                    let style = match latency {
                        0..15_000 => Style::Good,
                        15_000..40_000 => Style::Warning,
                        _ => Style::Bad,
                    };
                    let text = format!("{:.1} ms (worst {:.1} ms)", ms(latency), ms(stats.worst));
                    row(15, "Round trip", style, &text);
                }
                None => row(15, "Round trip", Style::Dim, "measuring"),
            }
            let style = if stats.loss >= 2.0 {
                Style::Warning
            } else {
                Style::Good
            };
            row(17, "Packet loss", style, &format!("{:.1}%", stats.loss));
        }
        None if app.settings.pcs.is_empty() => {
            row(
                11,
                "Connection",
                Style::Warning,
                "no PC paired: tap PCs below",
            );
        }
        None => row(
            11,
            "Connection",
            Style::Warning,
            "waiting: run nctrl on your PC",
        ),
    }

    let pad = &app.pad;
    let mut pressed: Vec<&str> = Target::ALL
        .into_iter()
        .filter(|t| target_is_active(*t, pad))
        .map(|t| t.label(preset.kind))
        .collect();
    if app.screen != Screen::Dashboard {
        pressed = vec!["(paused while in the menus)"];
    }
    row(21, "Pressed", Style::Normal, &pressed.join(" "));
    let percent = |axis: i16| i32::from(axis) * 100 / i32::from(i16::MAX);
    let stick = |x, y| format!("{:>4} {:>4}", percent(x), percent(y));
    row(23, "Left stick", Style::Normal, &stick(pad.lx, pad.ly));
    row(24, "Right stick", Style::Normal, &stick(pad.rx, pad.ry));

    if let Some(notice) = &app.notice {
        grid.text(1, 28, Style::Bad, notice);
    }
    grid.text(
        2,
        1,
        Style::Title,
        concat!("nctrl ", env!("CARGO_PKG_VERSION")),
    );
    grid
}

fn target_is_active(target: Target, pad: &nctrl_protocol::PadState) -> bool {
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
    use crate::app::{Effect, Status};
    use crate::preset::{Kind, RawInput};
    use crate::settings::Settings;

    /// Taps the button with this label, then lets go.
    fn tap(app: &mut App, label: &str) {
        let found = buttons(app)
            .into_iter()
            .find(|b| b.label.trim_end() == label);
        let area = found
            .unwrap_or_else(|| panic!("no {label:?} on {:?}", app.screen))
            .area;
        let point = ((area.x * 8 + 4) as u16, (area.y * 8 + 4) as u16);
        app.frame(
            &RawInput {
                touch: Some(point),
                ..Default::default()
            },
            app.now,
        );
        app.frame(&RawInput::default(), app.now);
    }

    fn contains(grid: &Grid, text: &str) -> bool {
        grid.lines().any(|line| line.contains(text))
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

    #[test]
    fn buttons_fit_and_never_overlap() {
        let mut app = full_app();
        let edit = Edit {
            index: Some(0),
            draft: app.settings.preset(1),
        };
        for screen in [
            Screen::Dashboard,
            Screen::Presets,
            Screen::Edit(edit.clone()),
            Screen::PickTarget(edit, Source::A),
            Screen::Pcs,
            Screen::Pairing,
            Screen::Confirm(Question::Exit),
        ] {
            app.screen = screen;
            let mut used = [[false; BOTTOM.0]; BOTTOM.1];
            for b in buttons(&app) {
                assert!(
                    b.label.trim_end().len() <= b.area.w,
                    "{:?} is too wide",
                    b.label
                );
                for row in &mut used[b.area.y..b.area.y + b.area.h] {
                    for cell in &mut row[b.area.x..b.area.x + b.area.w] {
                        assert!(!*cell, "{:?} overlaps on {:?}", b.label, app.screen);
                        *cell = true;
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
        tap(&mut app, &format!("{:<8}{}", "A", "B"));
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
    fn touch_pads_work_while_held_and_menus_release_everything() {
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
        assert!(contains(&app.draw_top(), "A Guide"));
        input.touch = None;
        app.frame(&input, 0);
        tap(&mut app, "PCs");
        app.frame(&input, 0);
        assert_eq!(app.pad, Default::default());
    }

    #[test]
    fn the_ip_is_always_visible() {
        let mut app = full_app();
        assert!(contains(&app.draw_top(), "no Wi-Fi"));
        let ip = Some(Ipv4Addr::new(192, 168, 100, 200));
        app.set_status(Status {
            ip,
            battery: 4,
            charging: true,
        });
        assert!(contains(&app.draw_top(), "192.168.100.200"));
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
