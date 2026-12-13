"""Check the actual load image and vectors. Never write to a device."""

import struct
import subprocess
import sys
from pathlib import Path

elf, image = sys.argv[1:]
raw = Path(image).read_bytes()
base = 0x08010000
symbols = {}
for row in subprocess.check_output(["arm-none-eabi-nm", elf], text=True).splitlines():
    fields = row.split()
    if len(fields) == 3:
        symbols[fields[2]] = int(fields[0], 16)
assert len(raw) <= 224 * 1024
assert struct.unpack_from("<I", raw)[0] == 0x20018000
for index, name in [
    (1, "Reset"),
    (15, "SysTick"),
    (35, "USBFS_H_CAN1_TX"),
    (36, "USBFS_L_CAN1_RX0"),
    (71, "TMR7"),
]:
    (pointer,) = struct.unpack_from("<I", raw, index * 4)
    assert base < pointer < base + len(raw) and pointer == symbols[name] | 1, name
    assert pointer != symbols["DefaultHandler"] | 1
assert "dt_screen_build" in symbols and "fv_usb_init" in symbols
assert "chSysInit" not in symbols
stack = 0x20018000 - symbols["__euninit"]
assert stack >= 16384
print(f"Rev.D vectors OK. {len(raw)} bytes in flash, {stack} bytes left for stack.")
