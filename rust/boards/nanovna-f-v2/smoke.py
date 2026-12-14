"""Exercise the linked Rev.D firmware with Unicorn. No instrument access.

Model the clock flags, switch-selected ADC samples and DMA index. Stub the
physical LCD, touch, flash and CDC endpoints. Execute the actual reset,
Embassy tasks, SysTick, UI composition, RF code and binary protocol.
"""

from pathlib import Path
import math
import struct
import subprocess
import sys
import tomllib
from unicorn import (
    Uc,
    UC_ARCH_ARM,
    UC_MODE_THUMB,
    UC_MODE_MCLASS,
    UC_HOOK_MEM_READ,
    UC_HOOK_MEM_WRITE,
    UC_HOOK_CODE,
)
from unicorn.arm_const import (
    UC_ARM_REG_PC,
    UC_ARM_REG_SP,
    UC_ARM_REG_LR,
    UC_ARM_REG_R0,
    UC_ARM_REG_R1,
    UC_ARM_REG_R2,
    UC_ARM_REG_R3,
    UC_CPU_ARM_CORTEX_M4,
)

sys.path.insert(0, str(Path("../../../tools/nanovna-serial/src").resolve()))
from nanovna_serial.protocol import encode, decode, Message

elf, image = sys.argv[1:3]
symbols = {}
for line in subprocess.check_output(
    ["arm-none-eabi-nm", "-C", elf], text=True
).splitlines():
    parts = line.split(maxsplit=2)
    if len(parts) == 3:
        symbols[parts[2]] = int(parts[0], 16)
uc = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
uc.ctl_set_cpu_model(UC_CPU_ARM_CORTEX_M4)
for base, length in [
    (0x08000000, 0x100000),
    (0x20000000, 0x18000),
    (0x40000000, 0x30000),
    (0x60000000, 0x21000),
    (0xA0000000, 0x2000),
    (0xE0000000, 0x100000),
]:
    uc.mem_map(base, length)
raw = Path(image).read_bytes()
calibrated = "--calibrated" in sys.argv
uc.mem_write(0x08000000, b"\xff" * 0x100000)
uc.mem_write(0x08010000, raw)
uc.mem_write(0x20000000, b"\xa5" * 0x18000)
if calibrated:
    # Populate a valid V0.17 slot 0 with a known directivity term and unit tracking.
    slot = bytearray(28 + 5 * 201 * 8)
    struct.pack_into(
        "<5I3H",
        slot,
        0,
        0x44543246,
        50000,
        3000000000,
        50000,
        3000000000,
        0x161,
        201,
        201,
    )
    for k in range(201):
        struct.pack_into("<f", slot, 28 + 8 * k, 0.1)
        struct.pack_into("<f", slot, 28 + 8 * (402 + k), 1.0)
    checksum = 0
    for (value,) in struct.iter_unpack("<I", slot):
        checksum = (((checksum << 5) | (checksum >> 27)) + value) & 0xFFFFFFFF
    uc.mem_write(0x08081000, bytes(slot) + struct.pack("<I", checksum))
sp, reset = struct.unpack_from("<II", raw)
uc.reg_write(UC_ARM_REG_SP, sp)


def set32(a, v):
    uc.mem_write(a, struct.pack("<I", v & 0xFFFFFFFF))


def get(a):
    return struct.unpack("<I", uc.mem_read(a, 4))[0]


events = set()


def hook(symbol, fn):
    def call(cpu, pc, size, context):
        events.add(symbol)
        fn()

    addr = symbols[symbol]
    uc.hook_add(UC_HOOK_CODE, call, begin=addr, end=addr)


def ret(value=0):
    uc.reg_write(UC_ARM_REG_R0, value)
    uc.reg_write(UC_ARM_REG_PC, uc.reg_read(UC_ARM_REG_LR))


# Retain LCD pixels between calls just like the physical panel.
pixels = bytearray(480 * 798 * 2)
rows = 0
finger = None


def blit():
    global rows
    y = uc.reg_read(UC_ARM_REG_R1) - 1  # one line of top margin
    h = uc.reg_read(UC_ARM_REG_R3)
    assert uc.reg_read(UC_ARM_REG_R0) == 0 and uc.reg_read(UC_ARM_REG_R2) == 480
    assert 0 <= y < y + h <= 798
    pixels[y * 960 : (y + h) * 960] = uc.mem_read(
        get(uc.reg_read(UC_ARM_REG_SP)), h * 960
    )
    rows += h
    ret()


def touch():
    if finger is not None:
        set32(uc.reg_read(UC_ARM_REG_R0), finger[0])
        set32(uc.reg_read(UC_ARM_REG_R1), finger[1])
    ret(int(finger is not None))


hook("lcd_blit_swapped", blit)
hook("touch_raw", touch)
for name in [
    "delay_ms",
    "udelay",
    "lcd_init",
    "fill",
    "flash2_write",
    "flash2_erase",
    "ui_touch_cal_exec",
    "spi_flash_read",
    "bat_init",
]:
    hook(name, ret)
hook("bat_pin_mv", lambda: ret(2000))
for name in [
    "fv_panel_init",
    "fv_usb_init",
    "fv_ui_init",
    "dt_screen_build",
    "dt_gfx_render",
]:
    hook(name, lambda: None)
hook("fv_input", lambda: None)
hook("stop", uc.emu_stop)

# RF simulation. Reference amplitude 1000, S11 = 0.3, S21 = 0.5j.
ring = symbols["nanovna_f_v2::hardware::RING"]
pos = 0
ticks = 0
release = None
gpio = {}


def gpio_change(cpu, access, address, size, value, context):
    gpio[address] = (gpio.get(address, 0) | value & 65535) & ~(value >> 16)


uc.hook_add(UC_HOOK_MEM_WRITE, gpio_change, begin=0x40010810, end=0x40011010)


def read(cpu, access, address, size, value, context):
    global pos, ticks
    v = get(address)
    if address == 0x40021000:
        set32(address, v | ((v & 0x1010001) << 1))
    elif address == 0x40021004:
        set32(address, (v & ~12) | ((v & 3) << 2))
    elif address == 0x40012408:
        set32(address, v & ~12)
    elif address == 0x4002000C:
        x = bool(gpio.get(0x40010C10, 0) & 1)
        ref = bool(gpio.get(0x40011010, 0) & 16)
        amp = 500 if x else 1000 if ref else 300
        phase = math.pi / 2 if x else 0
        for _ in range(30):
            s = round(2048 + amp * math.cos(2 * math.pi * (pos % 10) / 10 + phase))
            uc.mem_write(ring + 2 * pos, struct.pack("<H", s))
            pos = (pos + 1) % 3000
        set32(address, 3000 - pos)
    elif address == 0x40001024:
        ticks += 10
        if release is not None and ticks >= release:
            set32(0x40011008, 0)
        set32(address, ticks)


for reg in (0x40021000, 0x40021004, 0x40012408, 0x4002000C, 0x40001024):
    uc.hook_add(UC_HOOK_MEM_READ, read, begin=reg, end=reg)

incoming = bytearray()
sent = bytearray()


def receive():
    payload = bytes(incoming[:64])
    del incoming[:64]
    if payload:
        uc.mem_write(uc.reg_read(UC_ARM_REG_R0), payload)
    ret(len(payload))


def transmit():
    sent.extend(uc.mem_read(uc.reg_read(UC_ARM_REG_R0), uc.reg_read(UC_ARM_REG_R1)))
    ret(1)


hook("fv_connected", lambda: ret(1))
hook("fv_read", receive)
hook("fv_write", transmit)
disasm = subprocess.check_output(["arm-none-eabi-objdump", "-d", elf], text=True)
(wfe,) = [
    int(line.split(":")[0], 16) for line in disasm.splitlines() if line.endswith("wfe")
]


def run(pc):
    uc.emu_start(pc | 1, wfe, count=15_000_000)
    assert uc.reg_read(UC_ARM_REG_PC) == wfe, (events, hex(uc.reg_read(UC_ARM_REG_PC)))


def tick():
    for irq in ["SysTick", "TMR7"]:
        context = uc.context_save()
        uc.reg_write(UC_ARM_REG_LR, wfe | 1)
        run(symbols[irq])
        uc.context_restore(context)
    run(wfe + 2)


def exchange(kind, req, payload=b""):
    incoming.extend(encode(kind, req, payload))
    frames = []
    for _ in range(2000):
        tick()
        while 0 in sent:
            n = sent.index(0)
            frame = decode(bytes(sent[:n]))
            del sent[: n + 1]
            assert frame.request_id == req
            frames.append(frame)
            if frame.kind != Message.DATA:
                return frames
    raise AssertionError(("timeout", kind, events))


run(reset)
assert "dt_screen_build" in events and "fv_usb_init" in events
assert get(0xE000ED08) == 0x08010000 and get(0xE000E014) == 167999
assert get(0x40020014) == ring
print("Linked boot reached DipStick menu with SysTick, ADC DMA and CDC enabled.")
(hello,) = exchange(Message.HELLO, 1)
version = tomllib.loads(Path("Cargo.toml").read_text())["package"]["version"]
assert Path(image).name == f"NanoVNA-FV2-RevD-Rust-{version}.bin"
assert f"DipStick Rust {version}".encode() + b"\0" in raw
about = bytes(uc.mem_read(symbols["dt_fv2_about"], 56)).split(b"\0", 1)[0]
lcd = uc.mem_read(symbols["lcd_id"], 3).hex().upper()
assert about == f"F V2 Rust {version} \x80 LCD {lcd}".encode("latin1"), about
assert hello.kind == Message.HELLO_REPLY
assert hello.payload[2:] == f"FV2-RevD-Rust-{version} Embassy S21-raw".encode()
print(f"Rust {version} matches the boot screen, About, USB and filename.")
frames = exchange(Message.SWEEP, 2, struct.pack("<IIH", 50000, 3000000000, 101))
assert frames[-1].kind == Message.DONE, frames
samples = []
for frame in frames[:-1]:
    assert struct.unpack_from("<H", frame.payload)[0] == len(samples)
    samples.extend(struct.iter_unpack("<Iffff", frame.payload[2:]))
assert len(samples) == 101 and samples[0][0] == 50000 and samples[-1][0] == 3000000000
for hz, i, q, a, b in samples:
    assert (
        abs(complex(i, q) - (0.2 if calibrated else 0.3)) < 0.002
        and abs(complex(a, b) - 0.5j) < 0.002
    ), (hz, i, q, a, b)
(status,) = exchange(Message.CAL_STATUS, 3)
assert status.kind == Message.CAL_STATUS_REPLY and status.payload[-4:] == struct.pack(
    "<HH", 2, 99 if calibrated else 3
)
assert bool(struct.unpack_from("<H", status.payload, 2)[0] & 0x100) == calibrated
(bad,) = exchange(Message.SWEEP, 4, struct.pack("<IIH", 50000, 3000000001, 11))
assert bad.kind == Message.ERROR and bad.payload == b"\x02"
(rocker,) = exchange(Message.ROCKER_STATUS, 5)
assert rocker.kind == Message.ROCKER_STATUS_REPLY and len(rocker.payload) == 16
print(
    "Linked 101-point sweep passed with synthetic DMA and CDC. Calibrated:", calibrated
)

if not calibrated:
    # U starts with active, dirty, have, view, sel in dt_ui.c.
    def view():
        return uc.mem_read(symbols["U"] + 3, 1)[0]

    def check_pixels():
        # Repaint the same display list from scratch, compare every pixel.
        global rows
        before = bytes(pixels)
        context = uc.context_save()
        sp = uc.reg_read(UC_ARM_REG_SP) - 8
        uc.reg_write(UC_ARM_REG_SP, sp)
        uc.reg_write(UC_ARM_REG_LR, wfe | 1)
        run(symbols["dt_gfx_invalidate"])
        uc.reg_write(UC_ARM_REG_LR, wfe | 1)
        uc.reg_write(UC_ARM_REG_R0, 0)
        uc.reg_write(UC_ARM_REG_R1, 532)
        uc.reg_write(UC_ARM_REG_R2, symbols["spi_buffer"])
        uc.reg_write(UC_ARM_REG_R3, 480 * 16)
        set32(sp, symbols["dt_flush"] | 1)
        rows = 0
        run(symbols["dt_gfx_render"])
        uc.context_restore(context)
        assert rows == 798 and pixels == before

    def press(ms, expected, pin=8):
        global ticks, release
        ticks += 300  # key debounce
        release = ticks + 10 * ms
        set32(0x40011008, 1 << pin)
        for _ in range(100):
            tick()
            if view() == expected and ticks >= release:
                break
        assert view() == expected, (ms, view(), expected)
        set32(0x40011008, 0)
        release = None
        ticks += 300
        for _ in range(50):
            tick()

    assert view() == 0
    assert rows == 798, rows
    original = bytes(pixels)
    # A full circuit covers adjacent moves and wraparound in both directions.
    for index, pin in enumerate([7] * 9 + [9] * 9, 1):
        rows = 0
        press(60, 0, pin)
        assert 0 < rows < 399, rows
        assert (pixels == original) == (index % 9 == 0)
        if index == 1:
            print(f"Menu move painted {rows}/798 rows.")
        check_pixels()

    # Install an identity touch mapping in simulated RAM only (config_t).
    cfg = symbols["config"]
    uc.mem_write(cfg + 10, b"\x01")
    uc.mem_write(cfg + 12, struct.pack("<5i", 0, 60, 360, 150, 500))
    finger = (180, 385)  # Calibrate row
    rows = 0
    start = ticks
    for _ in range(30):
        tick()
        if view() == 5:
            break
    assert view() == 5 and rows > 0 and ticks - start < 500
    assert get(symbols["touch_down"]) == 1
    check_pixels()
    for _ in range(60):
        tick()
    assert view() == 5  # holding the finger must not select a range
    finger = None
    for _ in range(30):
        tick()
    assert get(symbols["touch_down"]) == 0
    press(550, 0)
    check_pixels()
    finger = (180, 385)
    for _ in range(30):
        tick()
    assert view() == 5
    finger = None
    for _ in range(30):
        tick()
    assert get(symbols["touch_down"]) == 0
    print("Touch rendered before lift, ignored hold and accepted the next tap.")
    press(550, 0)
    press(60, 5)  # Calibrate
    press(60, 6)  # range -> wizard
    (busy,) = exchange(Message.SWEEP, 6, struct.pack("<IIH", 14000000, 14350000, 11))
    assert busy.kind == Message.ERROR and busy.payload == b"\x03"
    press(550, 5)
    press(550, 0)
    print(
        "Center press, calibration exclusion, hold to exit and return to menu passed."
    )
