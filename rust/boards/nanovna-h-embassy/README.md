# DipStick on the STM32F072

`rust/run check-dipstick` builds this board with Rust 1.99.1 for
`thumbv6m-none-eabi`. [Build instructions](../../../README.md#build-and-check-the-f072-image)
cover prerequisites and image location. The image starts at 0x08000000.
The linker reserves the top 32 KiB of flash for five calibration slots and
configuration. RAM ends before the DFU word at 0x20003ff0.

## Execution

* The board checks the DFU word and center rocker before clock setup.
  Holding center through power-on and releasing it selects ROM DFU.
* Embassy STM32 sets up the 48 MHz system clock and USB-synchronized HSI48.
  The RTC clock selection runs first so a warm boot preserves backup words.
  TIM3 drives Embassy time. TIM2 gives the instrument its 10 µs ticks.
* The TIM7 Embassy interrupt executor runs the USB device, CDC receiver and
  sender together. It uses the same USB endpoint assignments and bounded
  rings as the H4. USB and rocker interrupts can preempt that task.
* DMA1 channel 4 has the highest priority. Its interrupt copies the completed
  stereo half and rejects blocks that DMA has started to overwrite.
  The foreground owns the sweep, settings, display buffer and DipStick
  event loop. SysTick wakes it at least once per millisecond.
* The C code in the board build consists of the adapted Lite panel and
  analyzer, fonts and a small formatter. See [the integration notes](../../backend/dipstick/).
  The board links without the ChibiOS runtime or its drivers.

## Verification

`checks/embassy_f072.py` runs the release ELF under Unicorn. It checks the
vectors, both DFU triggers, the first poll of the USB executor, complex
measurements and the shared [panel scenarios](../../checks/dipstick.py).
The model drives the CDC rings directly. A real USB host must verify
enumeration and transfers. The stack watermark applies to the paths
exercised by the model and gives no worst-case interrupt nesting guarantee.

The older F072 build can be compared with `rust/run check-dipstick-retained`.
Its USB version omits the `-e` suffix. Both use the same storage layout and
[binary USB client](../../../tools/nanovna-serial/).

## Hardware check

On 2026-12-12, a NanoVNA-H running the [5dafcd7d build](https://github.com/halbritt/NanoVNA-DipStick-Rust/commit/5dafcd7d42b177dc4eb90a723b2ff262934c3526)
reported `1.2.50-h1-ds0.15-e` over USB after a DFU restart. Full flash
readback matched the 86,072-byte image, page padding and all untouched
bytes. The five calibration slots and settings were unchanged.

The binary client read rocker status and acquired 101 complex S11 and S21
samples from 50 kHz to 900 MHz. The device reported slot 0 correction
without interpolation. This checks acquisition and data transfer. Physical
controls, screen alignment and RF accuracy still need separate bench tests.

Image SHA-256 is `ac09a5858adbe537ed649a4e598db68e418a610f3588e1b9d64eefb979bc2be1`.
