# nctrl

Use a Nintendo 3DS as a gamepad on Linux, over Wi-Fi.

The PC connects to the 3DS, not the other way around, so your PC needs no open port while you play.

- Shows up as an Xbox 360 or DualShock 4 controller
- Custom presets, edited and saved on the 3DS
- Dashboard with connection status, battery, a latency graph and packet loss
- Either screen can be turned off while you play
- Three extra buttons on the touch screen (L3, Guide and R3 by default)

You need a 3DS with custom firmware.

## Install

### On the PC

```sh
cargo install --locked --git https://github.com/ardubev16/nctrl nctrl
```

Allow your user to create gamepads without root, once:

```sh
nctrl udev | sudo tee /etc/udev/rules.d/60-nctrl.rules
sudo udevadm control --reload && sudo udevadm trigger /dev/uinput
```

If `/dev/uinput` does not exist, run `sudo modprobe uinput` first.

### On the 3DS

1. Get `nctrl.cia`. It is in the `nctrl-3ds` artifact of the latest [CI run]:

   ```sh
   gh run download --repo ardubev16/nctrl --name nctrl-3ds
   ```

2. Run `nctrl install nctrl.cia`. It shows a QR code.
3. On the 3DS, open FBI, choose **Remote Install**, then **Scan QR Code**.

This step does need an incoming connection: allow TCP port 8080 from your network if you have a
firewall, and stop the command when you are done. FBI downloads over plain HTTP, so do this on a
network you trust.

[CI run]: https://github.com/ardubev16/nctrl/actions/workflows/ci.yml

## Use

Open nctrl on the 3DS and pair it once. On the 3DS, tap **PCs**, then **Pair a new PC**. On the PC:

```sh
nctrl pair 192.168.1.42   # the address shown on the 3DS
```

Type the code shown on the 3DS. From then on, just run `nctrl`.

If the 3DS changes address, pair again. A fixed address in your router's settings avoids that.

### If a game does not react

Run `nctrl run --verbose`. It prints what the 3DS sends, so press some buttons:

- **Nothing is printed**: the connection is the problem. Check the dashboard on the 3DS.
- **The buttons are printed**: the game is the problem. Windows games under Wine or Proton may ignore
  the virtual DualShock, because Wine only accepts that controller as a raw USB device. Choose an
  Xbox preset. Some games also need a restart to notice a new controller.

### Presets

Buttons keep their position: A on the 3DS is on the right, so it acts as B on an Xbox controller
and as Circle on a DualShock. Tap **Presets**, then **Customise**, to change any of it.

On an original 3DS or 2DS there is no ZL, ZR or C-Stick. In a custom preset you can put the
triggers on the touch screen buttons, or swap the sticks.

### Screens off

Tap a dark bottom screen to turn both screens back on. The touch screen buttons do not work while
the bottom screen is off.

## Security

- **Pairing** uses SPAKE2 with a six digit code. Listening in does not help to guess it, and each
  wrong guess changes the code. After five, pairing stops.
- **Everything after that** is encrypted and authenticated with ChaCha20-Poly1305, with new keys
  for every session. Forged and replayed packets are dropped.
- **The virtual device** has only gamepad buttons and axes. Even a hacked 3DS cannot type.
- **If the connection drops**, all buttons are released within 200 ms.

Known limits:

- The keys are stored unencrypted in `~/.config/nctrl` (readable only by you) and on the SD card.
  Someone who copies one can impersonate that device and decrypt sessions they recorded.
- The udev rule lets every program you run create input devices, including fake keyboards.
- Someone on your network can still interrupt the connection.

## Develop

| Path | What it is |
| --- | --- |
| `crates/protocol` | Pairing, encryption and packet format |
| `crates/console` | The 3DS app's logic and screens, without the hardware |
| `crates/host` | The `nctrl` command |
| `app-3ds` | The thin layer that runs `crates/console` on a real 3DS |
| `xtask` | Builds the CIA |

`cargo test` runs everything except the hardware layer, including the PC and 3DS code talking to
each other. `nctrl run --dry-run` prints the input instead of creating a gamepad.

The HOME menu logo is `packaging/banner.glb`. After changing it, convert it with [pycgfx]:
`python main.py banner.glb banner.cgfx`. Leave it without animations: some freeze the HOME menu.

To build the CIA you need [devkitARM] with the `3ds-dev` packages, clang, [cargo-3ds],
[bannertool] and [makerom]. `.github/workflows/ci.yml` has the exact steps. Then:

```sh
cargo xtask cia   # writes dist/nctrl.cia
```

[pycgfx]: https://github.com/skyfloogle/pycgfx
[devkitARM]: https://devkitpro.org/wiki/Getting_Started
[cargo-3ds]: https://github.com/rust3ds/cargo-3ds
[bannertool]: https://github.com/carstene1ns/3ds-bannertool
[makerom]: https://github.com/3DSGuy/Project_CTR
