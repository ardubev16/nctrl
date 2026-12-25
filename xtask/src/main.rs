//! Project chores. `cargo xtask cia` builds the 3DS app into `dist/`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

fn main() -> Result<()> {
    match std::env::args().nth(1).as_deref() {
        Some("cia") => cia(),
        _ => bail!("usage: cargo xtask cia"),
    }
}

fn cia() -> Result<()> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .canonicalize()?;
    let app = root.join("app-3ds");
    let dist = root.join("dist");
    fs::create_dir_all(&dist)?;

    // Drop what cargo set for this process, so rustup picks the toolchain pinned in app-3ds.
    run(Command::new("cargo")
        .args(["3ds", "build", "--release"])
        .current_dir(&app)
        .env_remove("CARGO")
        .env_remove("RUSTUP_TOOLCHAIN"))?;
    let built = app.join("target/armv6k-nintendo-3ds/release/nctrl-3ds");
    fs::copy(built.with_extension("3dsx"), dist.join("nctrl.3dsx"))?;

    let devkitarm = std::env::var_os("DEVKITARM").context("DEVKITARM is not set")?;
    let elf = dist.join("nctrl.elf");
    run(
        Command::new(Path::new(&devkitarm).join("bin/arm-none-eabi-strip"))
            .arg("-o")
            .args([&elf, &built.with_extension("elf")]),
    )?;

    let sound = dist.join("silence.wav");
    fs::write(&sound, silence())?;
    let banner = dist.join("nctrl.bnr");
    run(Command::new("bannertool")
        .arg("makebanner")
        .arg("-ci")
        .arg(root.join("packaging/banner.cgfx"))
        .arg("-a")
        .arg(&sound)
        .arg("-o")
        .arg(&banner))?;

    let cia = dist.join("nctrl.cia");
    run(Command::new("makerom")
        .args(["-f", "cia", "-target", "t", "-exefslogo"])
        .arg("-o")
        .arg(&cia)
        .arg("-elf")
        .arg(&elf)
        .arg("-rsf")
        .arg(root.join("packaging/nctrl.rsf"))
        .arg("-icon")
        .arg(built.with_extension("smdh"))
        .arg("-banner")
        .arg(&banner))?;

    for leftover in [elf, sound, banner] {
        fs::remove_file(leftover)?;
    }
    println!("Built {}", cia.display());
    Ok(())
}

fn run(command: &mut Command) -> Result<()> {
    let name = command.get_program().to_string_lossy().into_owned();
    let status = command
        .status()
        .with_context(|| format!("could not start {name}"))?;
    if !status.success() {
        bail!("{name} failed: {status}");
    }
    Ok(())
}

/// Banners must have a sound: a tenth of a second of 16-bit stereo silence.
fn silence() -> Vec<u8> {
    const RATE: u32 = 22_050;
    const FRAME: u32 = 4;
    let size = RATE / 10 * FRAME;
    let mut wav = Vec::new();
    wav.extend(b"RIFF");
    wav.extend((36 + size).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(RATE.to_le_bytes());
    wav.extend((RATE * FRAME).to_le_bytes());
    wav.extend((FRAME as u16).to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(size.to_le_bytes());
    wav.resize(wav.len() + size as usize, 0);
    wav
}
