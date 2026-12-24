//! App state: which screen is open and what each touch does.

use std::net::{Ipv4Addr, SocketAddr};

use nctrl_protocol::PadState;

use crate::grid::Grid;
use crate::link::{Link, Micros};
use crate::preset::{Kind, MAX_DEADZONE, Preset, RawInput, Source, Target, clean_name};
use crate::settings::{BUILT_IN, MAX_CUSTOM, Settings};
use crate::view;

/// Something only the hardware shell can do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Save(String),
    /// Which backlights should be on.
    Backlight {
        top: bool,
        bottom: bool,
    },
    /// Ask for a name with the system keyboard, then call [`App::rename`].
    AskName(String),
    Exit,
}

/// Facts about the console shown on the dashboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// `None` while Wi-Fi is off.
    pub ip: Option<Ipv4Addr>,
    /// 0 to 5.
    pub battery: u8,
    pub charging: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Screen {
    Dashboard,
    Presets,
    Edit(Edit),
    PickTarget(Edit, Source),
    Pcs,
    Pairing,
    Confirm(Question),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Edit {
    /// Which custom preset this replaces; `None` for a new one.
    pub index: Option<usize>,
    pub draft: Preset,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Question {
    Exit,
    DeletePreset(usize),
    ForgetPc(usize),
}

/// What a touch on a button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    /// Part of the gamepad, read every frame instead of once per tap.
    Pad(Source),
    Dashboard,
    Presets,
    Pcs,
    ToggleTop,
    ToggleBottom,
    BothOff,
    Ask(Question),
    Yes(Question),
    UsePreset(usize),
    EditPreset(usize),
    Pick(Source),
    SetTarget(Target),
    BackToEdit,
    ToggleKind,
    ToggleSticks,
    Deadzone(i8),
    Rename,
    SaveEdit,
    StartPairing,
}

pub struct App {
    pub(crate) settings: Settings,
    pub(crate) status: Status,
    pub(crate) screen: Screen,
    pub(crate) link: Link,
    pub(crate) top_on: bool,
    pub(crate) bottom_on: bool,
    pub(crate) pad: PadState,
    pub(crate) now: Micros,
    /// Shown on the dashboard, for example when settings could not be loaded.
    pub(crate) notice: Option<String>,
    was_touched: bool,
    /// The current touch only woke the screen up and must not press anything.
    ignore_touch: bool,
    effects: Vec<Effect>,
}

impl App {
    pub fn new(settings: Settings, notice: Option<String>) -> Self {
        Self {
            settings,
            status: Status::default(),
            screen: Screen::Dashboard,
            link: Link::default(),
            top_on: true,
            bottom_on: true,
            pad: PadState::default(),
            now: 0,
            notice,
            was_touched: false,
            ignore_touch: false,
            effects: Vec::new(),
        }
    }

    pub fn set_status(&mut self, status: Status) {
        self.status = status;
    }

    pub fn set_notice(&mut self, notice: String) {
        self.notice = Some(notice);
    }

    /// Handles a datagram and returns the answer to send back to where it came from.
    pub fn on_packet(&mut self, packet: &[u8], from: SocketAddr, now: Micros) -> Option<Vec<u8>> {
        let outcome = self.link.on_packet(packet, from, now, &mut self.settings);
        if outcome.settings_changed {
            self.save();
        }
        outcome.reply
    }

    /// Runs once per frame. Returns the input packet to send, if a PC is connected.
    pub fn frame(&mut self, input: &RawInput, now: Micros) -> Option<(Vec<u8>, SocketAddr)> {
        self.now = now;
        self.link.tick(now);
        let mut input = *input;
        self.on_touch(&mut input);
        let preset = self.settings.active();
        // In the menus the game sees a released pad.
        self.pad = match self.screen {
            Screen::Dashboard => preset.apply(&input),
            _ => PadState::default(),
        };
        self.link.input(preset.kind.into(), self.pad, now)
    }

    fn on_touch(&mut self, input: &mut RawInput) {
        let started = input.touch.is_some() && !self.was_touched;
        self.was_touched = input.touch.is_some();
        let Some(point) = input.touch else {
            self.ignore_touch = false;
            return;
        };
        if started && !self.bottom_on {
            self.set_backlight(true, true);
            self.ignore_touch = true;
        }
        if self.ignore_touch {
            return;
        }
        let hit = view::buttons(self)
            .into_iter()
            .find(|b| b.area.contains_pixel(point));
        match hit.map(|b| b.action) {
            Some(Action::Pad(source)) => input.press(source),
            Some(action) if started => {
                self.act(action);
                // The finger may now rest on a button of the next screen.
                self.ignore_touch = true;
            }
            _ => {}
        }
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Pad(_) => {}
            Action::Dashboard => {
                self.link.stop_pairing();
                self.screen = Screen::Dashboard;
            }
            Action::Presets => self.screen = Screen::Presets,
            Action::Pcs => {
                self.link.stop_pairing();
                self.screen = Screen::Pcs;
            }
            Action::ToggleTop => self.set_backlight(!self.top_on, self.bottom_on),
            Action::ToggleBottom => self.set_backlight(self.top_on, !self.bottom_on),
            Action::BothOff => self.set_backlight(false, false),
            Action::Ask(question) => self.screen = Screen::Confirm(question),
            Action::Yes(question) => self.confirmed(question),
            Action::UsePreset(index) => {
                self.settings.active_preset = index;
                self.save();
            }
            Action::EditPreset(index) => self.edit(index),
            Action::StartPairing => {
                self.link.start_pairing(self.now);
                self.screen = Screen::Pairing;
            }
            Action::Pick(source) => {
                if let Screen::Edit(edit) = &self.screen {
                    self.screen = Screen::PickTarget(edit.clone(), source);
                }
            }
            Action::BackToEdit => {
                if let Screen::PickTarget(edit, _) = &self.screen {
                    self.screen = Screen::Edit(edit.clone());
                }
            }
            Action::SetTarget(target) => {
                if let Screen::PickTarget(edit, source) = &self.screen {
                    let mut edit = edit.clone();
                    edit.draft.map.insert(*source, target);
                    self.screen = Screen::Edit(edit);
                }
            }
            Action::ToggleKind
            | Action::ToggleSticks
            | Action::Deadzone(_)
            | Action::Rename
            | Action::SaveEdit => self.change_draft(action),
        }
    }

    fn change_draft(&mut self, action: Action) {
        let Screen::Edit(edit) = &mut self.screen else {
            return;
        };
        let draft = &mut edit.draft;
        match action {
            Action::ToggleKind => draft.kind = draft.kind.other(),
            Action::ToggleSticks => draft.swap_sticks = !draft.swap_sticks,
            Action::Deadzone(step) => {
                draft.deadzone = draft.deadzone.saturating_add_signed(step).min(MAX_DEADZONE);
            }
            Action::Rename => self.effects.push(Effect::AskName(draft.name.clone())),
            Action::SaveEdit => {
                let (index, draft) = (edit.index, draft.clone());
                let presets = &mut self.settings.custom_presets;
                let index = match index {
                    Some(index) => {
                        presets[index] = draft;
                        index
                    }
                    None => {
                        presets.push(draft);
                        presets.len() - 1
                    }
                };
                self.settings.active_preset = BUILT_IN + index;
                self.screen = Screen::Presets;
                self.save();
            }
            _ => {}
        }
    }

    /// Opens the editor. Built-in presets are copied, since they cannot change.
    fn edit(&mut self, index: usize) {
        let mut draft = self.settings.preset(index);
        let index = index.checked_sub(BUILT_IN);
        if index.is_none() {
            if self.settings.custom_presets.len() >= MAX_CUSTOM {
                return;
            }
            draft.name = self.free_name(draft.kind);
        }
        self.screen = Screen::Edit(Edit { index, draft });
    }

    fn free_name(&self, kind: Kind) -> String {
        let taken = |name: &str| self.settings.custom_presets.iter().any(|p| p.name == name);
        (1..)
            .map(|n| format!("{} {n}", kind.label()))
            .find(|name| !taken(name))
            .expect("there are more numbers than presets")
    }

    fn confirmed(&mut self, question: Question) {
        match question {
            Question::Exit => self.effects.push(Effect::Exit),
            Question::DeletePreset(index) => {
                self.settings.custom_presets.remove(index);
                let deleted = BUILT_IN + index;
                let active = &mut self.settings.active_preset;
                if *active == deleted {
                    *active = 0;
                } else if *active > deleted {
                    *active -= 1;
                }
                self.screen = Screen::Presets;
                self.save();
            }
            Question::ForgetPc(index) => {
                let pc = self.settings.pcs.remove(index);
                if self.link.connected_to() == Some(pc.host_id()) {
                    self.link.disconnect();
                }
                self.screen = Screen::Pcs;
                self.save();
            }
        }
    }

    /// Answers [`Effect::AskName`]. Blank names are ignored.
    pub fn rename(&mut self, name: &str) {
        let name = clean_name(name);
        if let Screen::Edit(edit) = &mut self.screen
            && !name.is_empty()
        {
            edit.draft.name = name;
        }
    }

    fn set_backlight(&mut self, top: bool, bottom: bool) {
        (self.top_on, self.bottom_on) = (top, bottom);
        self.effects.push(Effect::Backlight { top, bottom });
    }

    fn save(&mut self) {
        self.effects.push(Effect::Save(self.settings.to_json()));
    }

    pub fn take_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.effects)
    }

    /// The goodbye to send before closing.
    pub fn disconnect(&mut self) -> Option<(Vec<u8>, SocketAddr)> {
        self.link.disconnect()
    }

    pub fn draw_top(&self) -> Grid {
        view::top(self)
    }

    pub fn draw_bottom(&self) -> Grid {
        view::bottom(self)
    }
}
