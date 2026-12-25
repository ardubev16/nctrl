//! The whole 3DS app minus the hardware, so it can be tested on a normal computer.
//!
//! The shell around it feeds [`App`] packets and button presses, and carries out the
//! [`Effect`]s it asks for.

mod app;
mod link;
mod paint;
mod preset;
pub mod scene;
mod settings;
mod view;

pub use app::{App, Effect, Status};
pub use link::{Micros, Stats};
pub use paint::Painter;
pub use preset::{Kind, Preset, RawInput, Source, Target};
pub use settings::{PairedPc, Settings};
