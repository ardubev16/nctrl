# nctrl

Turns a 3DS with custom firmware into a Linux gamepad over Wi-Fi. `README.md` covers installation,
use and the security model; this file is what you need to change the code.

## Map

| Path | What it is |
| --- | --- |
| `crates/protocol` | Pairing (SPAKE2), sessions (ChaCha20-Poly1305), packet layout. No I/O |
| `crates/console` | All 3DS logic and screens, no hardware. `app.rs` state, `view.rs` layout, `paint.rs` pixels, `link.rs` network, `preset.rs` mapping |
| `crates/host` | The `nctrl` command. `client.rs` is the PC's half of a session, without I/O; `gamepad.rs` is uinput |
| `app-3ds` | Thin hardware shell around `crates/console`. Separate workspace, nightly toolchain and lockfile |
| `xtask` | `cargo xtask cia` packages the 3DS app using `packaging/` |

One frame: `app-3ds` reads the buttons, `App::frame` maps them with the active preset and returns an
encrypted packet, `Client::on_packet` decodes it, `Gamepad::update` emits it.

## Commands

```sh
cargo fmt --all
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

Try the PC side without a console, in two terminals. The separate config folder keeps real pairings
safe, and the fake 3DS forgets its pairing when it stops:

```sh
cargo run --example fake_3ds
export XDG_CONFIG_HOME=/tmp/nctrl-dev
cargo run -p nctrl -- pair 127.0.0.1 && cargo run -p nctrl -- run --dry-run
```

To see the screens, give the fake 3DS a folder: `cargo run --example fake_3ds /tmp` keeps saving
`top.ppm` and `bottom.ppm` there.

`app-3ds` is not covered by the commands above. From inside it, with devkitPro installed:

```sh
cargo fmt --check
cargo 3ds clippy --locked -- -D warnings
```

Without devkitPro, push and let CI build it. CI (`.github/workflows/ci.yml`) also boots the app in
the Azahar emulator and checks that it answers `nctrl pair`. It lists the exact 3DS build steps.

## Rules

- Everything is in Rust. Use Conventional Commits.
- When a change is done and checked, commit it, push it and check that CI passes, without asking.
- The PC connects to the 3DS. Never make the PC listen, except in `nctrl install`.
- Nothing may require copying files to the SD card by hand.
- Put logic in `crates/console`, where it can be tested. `app-3ds` should only touch hardware.
- `protocol` and `console` must also build for the 3DS, so check that new dependencies do.
- Any change to packets or handshakes needs a new `VERSION` in `wire.rs`: the PC program and the CIA
  are updated separately.
- The virtual device declares only gamepad buttons and axes. Do not add keyboard or mouse codes.
- `Settings` files already exist on SD cards: new fields need a serde default.

## Easy to get wrong

- `view.rs` builds a list of shapes in pixels, 400x240 on top and 320x240 at the bottom. The font
  only has ASCII. `view::buttons` drives both drawing and touch. Tests check that buttons do not
  overlap and that texts fit.
- Never keep `gsp::Lcd` or `mcu::HWC` open: they serve one program at a time, and the console freezes
  when the HOME menu wants them. Open and close them around each use.
- Wine ignores the virtual DualShock because it only accepts that controller through hidraw. Test
  Windows games with an Xbox preset.
- On the PC and in `PadState`, stick Y grows downwards. The 3DS reports it upwards.
- Xbox X and Y use swapped evdev codes compared to DualShock, like the real drivers.
- The 3DS cannot rename over an existing file. See `storage.rs`.
- `app-3ds/rust-toolchain.toml` and the ctru-rs commit in `app-3ds/Cargo.lock` must be updated
  together: ctru-rs depends on unstable Rust features.
- If the app uses a new system service, add it to `ServiceAccessControl` in `packaging/nctrl.rsf`.
  The emulator test runs the `.3dsx`, so it will not notice a missing one.

## Status

As of 24 December 2026, tests, CI and the emulator check pass. On real hardware, installing through
FBI, pairing, and buttons reaching `/dev/uinput` work. Not confirmed there:

- the HOME button: it froze the app, and no longer keeping `gsp::Lcd` open should fix that
- the 3D banner in the HOME menu
- the battery percentage, and how long drawing takes on the original 3DS
- turning the screens off and on, including through the HOME menu
- saving settings, the on-screen keyboard and the C-Stick

Update this list as things are confirmed.

Idea not started: a default preset for models without ZL, ZR and C-Stick, with the triggers on the
touch buttons.
