# NanoVNA DipStick Rust

A fork of [HamRadioDude’s NanoVNA-DipStick](https://github.com/HamRadioDude/NanoVNA-DipStick)
with the [NanoVNA-H Rust firmware](https://github.com/halbritt/NanoVNA-H/commit/8e4f042d8938dab16074731c707a729ac6e42dca).
The 2.8-inch NanoVNA-H runs DipStick Lite’s portrait interface on a Rust sweep engine.
[Embassy](rust/boards/nanovna-h-embassy/) runs the F072 USB task and initializes the board.
Rust handles the display, storage and USB measurements. The adapted C screens,
analyzer and fonts come from [DipStick Lite 0.15](rust/backend/dipstick/README.md).

| Board | Rust DipStick status |
| --- | --- |
| NanoVNA-H (STM32F072) | Embassy is the default. Verified on hardware with a calibrated 101-point USB sweep. See [test results](rust/boards/nanovna-h-embassy/#hardware-check). |
| NanoVNA-H4 | Planned. The [Rust H4 instrument](rust/boards/nanovna-h4-embassy/) and upstream C DipStick are separate builds. |
| SYSJOINT NanoVNA-F V2 | [Rev.D Rust 0.1.0](rust/boards/nanovna-f-v2/) runs on Embassy with the upstream DipStick V0.17 UI and USB S11/S21. The earlier Embassy build passed boot and six [USB sweeps on hardware](rust/boards/nanovna-f-v2/#hardware-check). |

**Use the F072 image only on the NanoVNA-H.** The root Makefile builds upstream C firmware.
See [upstream instructions and credits](README-DipStick.md) for those targets.

## Build and check the F072 image

Use a full clone. The build extracts a [pinned C baseline](rust/checks/c-baseline.pin)
from Git history for the shared workspace. The Embassy image does not link ChibiOS. A ZIP download or shallow clone lacks that history.

Install Git, rustup, GNU Arm Embedded 8-2018-q4-major and Python 3.11 or later
with Unicorn 2.1.4. The [toolchain file](rust/rust-toolchain.toml) selects Rust
1.99.1 and its ARM targets. If necessary, set `ARM_GCC_BIN` to the toolchain’s
`bin` directory and `BOOT_PYTHON` to the Python executable with Unicorn.

```sh
git clone https://github.com/halbritt/NanoVNA-DipStick-Rust.git
cd NanoVNA-DipStick-Rust
export CARGO_TARGET_DIR="$HOME/.cache/build/nanovna-rust-port/NanoVNA-DipStick-Rust"
rust/run check-dipstick
sha256sum "$CARGO_TARGET_DIR/dipstick-check/firmware.bin"
```

This builds the image and checks flash, RAM, stack usage, boot, buttons, touch,
USB and calibration in a Cortex-M0 model. It leaves the instrument untouched.
The original hardware-tested Embassy build `1.2.50-h1-ds0.15-e` used 86,072 of 98,304 application bytes.
The previous ChibiOS build `1.2.50-h1-ds0.15` remains available through
`rust/run check-dipstick-retained`. It writes to `dipstick-retained-check/` separately.

## Using DipStick

Hold the unit with the ports up. Tap a row or move the rocker and press to select.
Hold center for half a second to go back. The [calibration wizard](rust/README.md#dipstick-lite-on-the-f072)
writes a reflection calibration to the selected band’s slot, replacing any two-channel calibration there.

The [USB client](tools/nanovna-serial/) speaks the Rust binary protocol.
A host sweep returns to the menu and measures complex S11 and S21. Export
S11 as a Touchstone `.s1p` file to plot a Smith chart on the host.
The F072 Rust build omits SD support and the on-device Smith chart.

The following screens show simulated measurements from the F072 firmware.

![DipStick Lite menu, analyzer, keypad, cable tools and calibration screens](docs/rust-port/dipstick-f072.png)

[GPLv3](LICENSE) · [Font licenses](rust/backend/dipstick/FONTS-LICENSE.md)
