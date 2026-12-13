# DipStick Lite on the F072 Rust instrument

The UI, analyzer and compressed font data come from HamRadioDude's
[NanoVNA-DipStick](https://github.com/HamRadioDude/NanoVNA-DipStick/tree/0676c1e1de35250fc48e987646ec1706eccf3847)
at `0676c1e1de35250fc48e987646ec1706eccf3847` (Lite 0.15).
The code is GPL-3.0-or-later. See [LICENSE](LICENSE) and
[FONTS-LICENSE.md](FONTS-LICENSE.md) for the font terms.
This is a downstream integration with the NanoVNA-H Rust firmware.

## Source and ownership

* `dtl_ui.c` and `dt_analyzer.c` adapt the corresponding upstream
  `vna_modules` files. `dt.h` collects their declarations from `nanovna.h`.
  `dt_fonts.c` and `dt_fonts.h` are the original generated files. The linker
  drops unused fonts. Neither the SD stack nor the optional Smith view is enabled.
* `lite.c` adapts the F072 touch pin sequence from NanoVNA-D's `ui.c` and
  drives the screens one event at a time. The [Embassy board](../../boards/nanovna-h-embassy/)
  supplies the ADC, touch GPIO and math functions through `panel.h`.
  `format.c` handles the limited numeric formats the screens use. Only
  the older retained target uses ChibiOS, `vna_math.c` and `chprintf.c`.
* `rust/boards/nanovna-h/dipstick.rs` owns the main-thread interface.
  A single synchronous event lends the UI pointers to Rust's existing
  properties, settings, sample rows and LCD workspace. C releases access
  during each call into Rust. Interrupts handle contacts and audio without
  entering the UI. The LCD driver sends each strip before its memory can
  be reused. This board has no full-screen framebuffer.
* Live views yield between points. The Rust sweep engine measures only
  reflection locally. Coax Test borrows the second sample row for the
  open measurement. A host scan exits the local view, invalidates that
  measurement and reacquires both channels. Calibration and touch setup
  hold off host scans. Synchronous standard and cable measurements check
  for a center click to cancel and return BUSY to competing requests.
* The Rust storage code checks each flash image before the analyzer reads
  its calibration range. The wizard collects and solves in RAM, rejects
  singular standards, applies Lite's spike repair, then saves and verifies
  the selected slot. Cancel reloads the active saved calibration when possible.

## Checking the build

Run `rust/run check-dipstick` with the ARM toolchain and `BOOT_PYTHON`
described in the [build instructions](../../../README.md). The Cortex-M0 model
runs the release firmware from reset and checks bootloader handoff, framed
USB at the ring buffers, sweep data, calibration, GPIO rocker, touch ADC
and LCD transfers. It measures stack use for the tested paths. Actual
screen alignment, USB enumeration and RF accuracy require a bench check.
