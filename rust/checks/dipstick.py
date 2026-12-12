"""Exercise the portrait Lite frontend via GPIO, touch ADC, LCD DMA and binary USB."""

import struct
from pathlib import Path

from nanovna_serial import DeviceError, NanoVNA
from headless_antenna import Screen
from headless_device import LinkedF072
from instrument_flash import FlashModel, checksum
from instrument_stack import scan_tone


def panel_lite(image, archive, capture=None):
    storage = bytearray(archive)
    # Known 50 ohm calibration covering the three HF tools.
    slot = memoryview(storage)[:4252]
    struct.pack_into("<IIII", slot, 4, 1_500_000, 31_000_000, 1_500_000, 31_000_000)
    slot[208:-4] = b"".join(struct.pack("<ff", t, 0) * 101 for t in (0, 0, 1, 1, 0))
    struct.pack_into("<I", slot, -4, checksum(slot))
    # A short cable automatically retries on the VHF calibration.
    vhf = memoryview(storage)[6144 : 6144 + 4252]
    vhf[208:-4] = slot[208:-4]
    struct.pack_into("<I", vhf, -4, checksum(vhf))
    dev = LinkedF072(image, bytes(storage))
    flash = FlashModel(0x08018000, bytes(storage))
    flash.install(dev.uc)
    client = NanoVNA(dev, timeout=30)
    screen = Screen(dev, 240, 320)
    left, push, right = 1, 2, 3

    def snap(label, page):
        # The Lite view, selection and wizard progress in the actual linked image.
        state = bytes(dev.uc.mem_read(dev.syms["L"], 28))
        if capture:
            (capture / (label + ".rgb")).write_bytes(screen.frame)
        assert state[6] == page, (label, state.hex())
        return state

    def tap(x, y):
        # Invert the archived landscape touch calibration and the portrait turn.
        dev.touch = (
            round(530 + (y - 16) * 2930 / 287),
            round(795 + (239 - x - 16) * 2555 / 207),
        )
        dev.rocker_wait(30)
        dev.touch = None
        dev.rocker_wait(30)

    def back():
        dev.rocker_levels(4)
        dev.rocker_wait(40)
        dev.rocker_wait(550)
        dev.rocker_levels(0)
        dev.rocker_wait(40)

    def tone(gamma):
        dev.tones[0] = b"".join(struct.pack("<hh", *v) for v in scan_tone(gamma) * 2)

    def sweep():
        for i in range(102):
            tone(complex(0.04, (i - 50) / 110))
            dev.until_output()

    click = dev.bouncing_click
    client.sweep(1_000_000, 2_000_000, 2)
    dev.until_output()
    snap("menu", 0)
    assert screen.frame[:2] == bytes.fromhex("fe40")
    dev.uc.mem_write(dev.syms["USBD1"], bytes(1))
    click(push)
    assert snap("bands", 2)[7] == 5
    click(left)
    assert snap("30m", 2)[7] == 4
    click(right)
    click(push)
    before = dev.selects.copy()
    sweep()
    assert (
        snap("antenna", 1)[2]
        and dev.selects[0] > before[0]
        and dev.selects[1] == before[1]
    )
    assert flash.erases == [0x0801F800]
    back()
    snap("back", 0)
    tap(70, 60)
    tone(0.15 + 0.05j)
    for _ in range(22):
        dev.until_output()
    snap("tune", 3)
    tap(70, 100)
    snap("keypad", 13)
    tap(20, 300)
    tap(20, 300)
    tap(80, 90)
    sweep()
    snap("chart", 4)
    tap(20, 300)
    tap(80, 120)
    sweep()
    assert snap("hf", 11)[16]
    tap(20, 300)
    tap(80, 150)
    tone(0.8 - 0.1j)
    click(push)
    assert snap("cable", 5)[14]
    tap(20, 300)
    tap(80, 180)
    click(push)
    tone(complex(5 / 13, -12 / 13))
    click(push)
    assert snap("coax-short", 6)[17] == 2
    tone(complex(-5 / 13, 12 / 13))
    click(push)
    result = snap("coax", 6)
    assert (
        result[17] == 3 and abs(struct.unpack_from("<f", result, 24)[0] - 50) < 0.1
    ), result
    dev.reconnect()
    rows = client.sweep(14_000_000, 14_350_000, 101)
    assert all(abs(r.s21 - 0.25j) < 0.0001 for r in rows)
    dev.until_output()
    snap("usb", 0)
    tap(80, 210)
    snap("ranges", 7)
    click(push)
    assert client.rocker_status().calibration_menu
    try:
        client.sweep(1_000_000, 2_000_000, 2)
        raise AssertionError("USB replaced an in-progress calibration")
    except DeviceError as exc:
        assert exc.code == 3
    tone(0.94 + 0j)
    click(push)
    assert snap("cancel", 8)[10] == 1
    back()
    snap("ranges", 7)
    assert flash.storage(dev.uc)[:30720] == storage[:30720]
    # An operator override must not save a singular solve. Present the
    # same standard for open and short, then ignore the shape warning.
    click(push)
    click(push)
    click(push)
    assert snap("wrong-part", 8)[11] == 1
    tap(90, 300)
    tone(0j)
    click(push)
    assert snap("rejected", 9)[12] == 2
    assert flash.storage(dev.uc)[:30720] == storage[:30720]
    tap(90, 300)  # redo
    for index, gamma in enumerate((0.94, -0.94, 0)):
        assert snap(("open", "short", "load")[index], 8)[10] == index
        tone(complex(gamma))
        click(push)
    assert not snap("saved", 9)[12]
    flash.check_shadow(dev.uc)
    saved = flash.storage(dev.uc)
    assert saved[6144:30720] == storage[6144:30720]
    assert checksum(saved[:4252]) == struct.unpack_from("<I", saved, 4248)[0]
    tap(20, 300)
    tap(65, 245)
    snap("settings", 14)
    # Jog direction changes for the next click and can be restored by touch.
    tap(70, 90)
    click(right)
    assert snap("reversed", 14)[7] == 1
    tap(70, 90)
    tap(65, 245)
    assert snap("dfu-armed", 14)[5] == 1
    click(left)
    assert not snap("disarmed", 14)[5]
    back()
    snap("exit", 0)
    flash.check_shadow(dev.uc)
    assert flash.storage(dev.uc)[:30720] == saved[:30720]
    rebooted = LinkedF072(image, saved)
    with NanoVNA(rebooted, timeout=30) as host:
        status = host.calibration_status()
        assert status.calibration_enabled and status.slot == 0
        assert (status.start_hz, status.stop_hz) == (1_500_000, 31_000_000)
    print(
        "DipStick Lite portrait, rocker, touch, antenna, tune, keypad, SWR, HF, cable, coax, USB, OSL save/cancel/reboot passed.",
        dev.stack_use(),
    )


if __name__ == "__main__":
    import sys

    panel_lite(
        Path(sys.argv[1]),
        (
            Path(__file__).resolve().parents[1]
            / "fixtures/device/F072/storage-area.bin"
        ).read_bytes(),
        Path(sys.argv[2]),
    )
