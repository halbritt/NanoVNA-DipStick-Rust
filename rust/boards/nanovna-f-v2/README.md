# DipStick on the NanoVNA-F V2 Rev.D

Experimental firmware for the SYSJOINT **Rev.D with the AT32F403A**. One
Rev.D unit passed the [boot and USB sweep checks](#hardware-check). Panel
operation and RF accuracy still need hands-on verification. Do not install
this image on Rev.C, F V3, H4, NanoVNA V2 or the original F.

## Identifying the firmware

The F V2 Rust port uses its own version series, starting at **Rust 0.1.0**.
The original upstream C firmware uses **V0.17**. Earlier Embassy builds
reported 0.17 and 0.17.1 before the fork adopted independent numbering.

The board package version in [Cargo.toml](Cargo.toml) determines the boot
label, Settings → About, USB version reply and output filename. For example,
the first independently numbered build reports
`FV2-RevD-Rust-0.1.0 Embassy S21-raw` over USB.

## Build and check

Run `rust/boards/nanovna-f-v2/check` from the repository root. It needs
Rust 1.99.1 with the thumbv7em-none-eabihf target, a host C compiler, GNU Arm
13.2.Rel1, Python 3.11+, curl, GNU tar and uv. Set `FV2_GCC_BIN` to the
13.2.Rel1 bin directory if needed. The shared vna-fatfs build also needs
the Git revision in `rust/checks/c-baseline.pin` and GNU Arm 8-2018-q4-major.
Use a full clone and set `ARM_GCC_BIN` for that older toolchain if it is
outside `~/.cache/toolchains/gcc-arm-none-eabi-8-2018-q4-major/bin`.
BOOT_PYTHON can select an existing
interpreter with Unicorn 2.1.4. The first build fetches the pinned
[Artery library](https://github.com/ArteryTek/AT32F403A_407_Firmware_Library/tree/ff2e35beda7d96421754dc7c990cc53cd9e50fc9)
with a SHA-256 check. The board has a separate Cargo lockfile and time base.

The output is `NanoVNA-FV2-RevD-Rust-0.1.0.bin` under CARGO_TARGET_DIR,
which defaults to `~/.cache/build/nanovna-dipstick/fv2-embassy`. The checker
builds without writing to any instrument. It checks the initial stack, the
reset and interrupt vectors, the image extent and a 16 KiB minimum stack
reserve. This reserve is a link constraint, not a measured worst-case stack.

Host tests compare synthesizer writes and settling times with the original C
driver, exercise complex ratios across DMA wrap, and check control framing.
Unicorn runs the linked image from reset with simulated peripheral inputs and
CDC packets. It checks menu construction, center-button navigation, modal
calibration, a 101-point sweep from 50 kHz to 3 GHz and a second run with
a 201-point calibration fixture. Simulated data cannot validate the RF path.

## Touch and menu updates

Since the earlier Embassy 0.17.1 build, a tap updates the screen as soon as the controller confirms contact.
The foreground loop watches for release while continuing to run. A held
finger cannot select another row on the new screen. The middle key still
selects on release and goes back after a half-second hold.

The renderer compares the drawing commands in each 16-row strip with
the last frame. It copies text into a separate buffer because the UI
reuses its strings. It always repaints strips containing mutable graphics.
Touch calibration writes directly to the display, so it invalidates the
saved frame.

The emulator walks the menu in both directions, including wraparound, and
compares the resulting pixels with a full repaint after every move. The
first adjacent move writes 128 of 798 rows. This measures display traffic.
Actual touch latency still needs a check on the instrument.

## Hardware check

On 2026-12-13, a Rev.D unit booted the 164,500-byte build from
[`ffdb3e64`](https://github.com/halbritt/NanoVNA-DipStick-Rust/commit/ffdb3e64ce0b2e4737ed9eeb4975b86f8b385922).
It enumerated as `2e3c:5740` and reported `FV2-RevD-Embassy-0.17 S21-raw`.
Slot 1 retained a 201-point reflection calibration from 45 to 475 MHz.

All six USB sweeps returned the requested 101 frequencies with finite
complex S11 and S21 readings at every point.

| Span | Sweeps | Reported S11 correction |
| --- | ---: | --- |
| 120–150 MHz, across the 135 MHz source change | 2 | Slot 1 |
| 50 kHz–3 GHz | 2 | Off, outside slot coverage |
| 45–260 MHz and 260–475 MHz | 1 each | Slot 1 |

The last two sweeps covered all 201 saved frequencies, sharing the 260 MHz
endpoint. These checks establish acquisition and calibration selection.
RF accuracy still requires comparison with known standards. S21 was raw
throughout.

## Board design

The [Rev.D hardware notes](../../../NANOVNA_F_V2/README.md#hardware-notes-revd)
describe the pin map. The updater occupies the first 64 KiB. The 224 KiB
application starts at 0x08010000 and must end before 0x08048000. DipStick
stores configuration, results and calibration in bank two at 0x08080000.
The USB update volume is separate SPI storage. Its contents do not back up
the installed program. Keep a known-good Rev.D image for recovery.

Rust owns startup, the Embassy executors, synthesizer programming, RF
switching, ADC1 circular DMA, phase-sensitive sampling, reflection correction
and the USB command protocol. The foreground task owns all RF, UI and flash
operations. It yields during live sweep settling and checks input between
points. DipStick V0.17 supplies the C screens, fonts, touch handling,
standard collection, calibration solver, flash layout and board initialization.
Modal operations are synchronous. The USB task uses an unused interrupt
vector and can respond while the UI waits for a release. No ChibiOS is linked.

The [community HAL](https://github.com/giedriuslt/at32f403a-embassy-rs/tree/5d59d7b9ff80640213f543f2c3ff715f786a0da9)
provides the 1 kHz SysTick driver, PAC and USB clock setup. The existing C clock
sequence starts the 12 MHz crystal and sets the core to 168 MHz and ADC to
21 MHz. ADC timing is independent of Embassy time. Each 150 kHz period has
ten samples. Reference and test measurements use the same ring positions
modulo ten, even when the RF input changes between them. Artery's CDC class
and interrupt driver handle the device endpoints. The build adapts the
product string and bounds class requests to the command buffer.

## Install and verify

1. Check Rev.D in the instrument's original About screen. Hold the middle
   square key while switching on with USB attached. The updater presents
   a small FAT drive. Never format it.
2. Copy the checked Rev.D binary to the root as `update.bin`. Sync and
   verify the file before ejecting the drive.
3. Switch off and back on with all keys released. Leave power on during
   installation. Check Settings → About for **F V2 Rust 0.1.0**.
   To restore the earlier C build, repeat with its Rev.D binary.
4. Confirm USB CDC (2e3c:5740) and the reported firmware version before
   using the [serial client](../../../tools/nanovna-serial/). Check rocker
   releases, the touch targets, long press to return, and cold boot.
5. Use open, short and load on port 1 to check the calibration wizard and
   check the saved result after restart. Compare complex readings on known
   loads and a through cable below and above the 135 MHz source change.

## USB measurements

The binary v1 interface accepts 1–101 points from 50 kHz to 3 GHz. Use
`cal-status` to check the active slot. S11 correction applies to a host
sweep only when the active calibration covers the entire span. S21 is the
raw complex port 2/reference ratio. The on-device wizard is one-port only.
Use the client's `--thru` option for complex through normalization. This
does not correct isolation or port mismatch. Treat S21 as experimental
until confirmed against bench standards.
