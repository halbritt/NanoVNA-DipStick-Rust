"""F072 Embassy release ELF. Model USB at the two CDC rings, not on the wire."""

import subprocess
import sys
from pathlib import Path
from unicorn import (
    Uc,
    UC_ARCH_ARM,
    UC_MODE_THUMB,
    UC_MODE_MCLASS,
    UC_HOOK_MEM_READ,
    UC_HOOK_CODE,
)
from unicorn import arm_const as reg
from boot import TOOLS, FLASH, RAM, RCC, TIMER, load_image, symbols
from headless_device import LinkedF072, rom_recovery
from dipstick import panel_lite
from nanovna_serial import NanoVNA


class Embassy(LinkedF072):
    # HF overview runs several full-screen updates between waits on M0.
    instruction_budget = 8_000_000

    def __init__(self, image, saved_storage=None):
        self.uc = u = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
        u.ctl_set_cpu_model(reg.UC_CPU_ARM_CORTEX_M0)
        for base, size in (
            (FLASH, 0x20000),
            (RAM, 0x4000),
            (0x1FFFC000, 0x4000),
            (TIMER, 0x30000),
            (0x48000000, 0x10000),
            (0xE0000000, 0x100000),
        ):
            u.mem_map(base, size)
        u.mem_write(RAM, b"\x55" * 0x4000)
        u.mem_write(FLASH, b"\xff" * 0x20000)
        if saved_storage:
            u.mem_write(FLASH + 0x18000, saved_storage)
        self.syms = symbols(image)
        load_image(u, image)
        self.init_stream()
        for old, new in [("Vector54", "EXTI0_1"), ("Vector58", "EXTI2_3")]:
            self.syms[old] = self.syms[new]
        (self.configured,) = [
            v for k, v in self.syms.items() if "usb14BUS_CONFIGURED" in k
        ]
        for irq in (5, 6, 11, 16, 18, 31):
            assert self.word(FLASH + 4 * (irq + 16)) != self.syms["DefaultHandler"] + 1
        for a in (
            RCC,
            RCC + 4,
            RCC + 0x20,
            RCC + 0x24,
            RCC + 0x34,
            0x40012408,
            0x40012400,
        ):
            u.hook_add(UC_HOOK_MEM_READ, self.ready_bit, begin=a, end=a)
        u.reg_write(reg.UC_ARM_REG_SP, self.word(FLASH))
        u.reg_write(reg.UC_ARM_REG_XPSR, 1 << 24)
        u.reg_write(reg.UC_ARM_REG_PC, self.word(FLASH + 4))
        for key in ("panel_idle", "wait_for_interrupt"):
            addr = self.syms[key]
            u.hook_add(UC_HOOK_CODE, self.wait, key, begin=addr, end=addr)
        try:
            self.init_panel()
        except Exception:
            print(
                "pc",
                hex(u.reg_read(reg.UC_ARM_REG_PC)),
                "lr",
                hex(u.reg_read(reg.UC_ARM_REG_LR)),
            )
            raise

    def ready_bit(self, u, access, a, size, value, user):
        v = self.word(a)
        if a == RCC:
            self.put(a, v | ((v & 0x1010001) << 1))
        elif a == RCC + 4:
            self.put(a, (v & ~12) | ((v & 3) << 2))
        elif a in (RCC + 0x20, RCC + 0x24, RCC + 0x34):
            self.put(a, v | ((v & 0x10001) << 1))
        elif a == 0x40012408:
            self.put(a, v & 0x7FFFFFFF)
        elif self.word(a + 8) & 1:
            self.put(a, v | 1)

    def reconnect(self):
        self.uc.mem_write(self.configured, b"\1")
        a = self.syms["usb_generation"]
        self.put(a, self.word(a) + 1)

    def disconnect(self):
        self.uc.mem_write(self.configured, b"\0")

    def pump(self):
        for direction, n in [("rx", 64), ("tx", 128)]:
            base = self.syms["vna_usb_" + direction + "_ring"]
            head, tail = self.word(base + n), self.word(base + n + 4)
            if direction == "rx":
                count = min(len(self.rx), n - (head - tail))
                for i, b in enumerate(self.rx[:count]):
                    self.uc.mem_write(base + (head + i) % n, bytes([b]))
                self.put(base + n, head + count)
                del self.rx[:count]
            else:
                for i in range(tail, head):
                    self.tx.extend(self.uc.mem_read(base + i % n, 1))
                self.put(base + n + 4, head)

    def wait(self, u, pc, size, key):
        if not self.ready:
            assert self.word(0x40020044) == 0x35A7
            assert self.word(0x4000381C) == 0xDB0
            self.ready = True
            self.reconnect()
        self.finish(0)
        self.put(TIMER + 0x24, self.word(TIMER + 0x24) + 25)
        self.pump()
        if self.tx:
            self.stop("output")
        elif key == "panel_idle" and self.word(
            self.syms["vna_usb_rx_ring"] + 64
        ) == self.word(self.syms["vna_usb_rx_ring"] + 68):
            self.stop("idle")
        elif self.audio and key != "panel_idle":
            self.stop("audio")

    def interrupt(self, name, argument, irq):
        u = self.uc
        if irq == 11:
            self.put(0x40020000, argument << 12)
            name = "DMA1_CHANNEL4_5_6_7"
        state = u.context_save()
        u.reg_write(reg.UC_ARM_REG_XPSR, (1 << 24) | (16 + irq))
        u.reg_write(reg.UC_ARM_REG_MSP, (u.reg_read(reg.UC_ARM_REG_MSP) & ~7) - 32)
        u.reg_write(reg.UC_ARM_REG_LR, FLASH | 1)
        u.emu_start(self.syms[name] | 1, FLASH, count=150000)
        assert u.reg_read(reg.UC_ARM_REG_PC) == FLASH, name
        u.context_restore(state)

    def stack_use(self):
        base = self.syms["__euninit"]
        end = self.syms["_stack_start"]
        free = end - base
        used = len(bytes(self.uc.mem_read(base, free)).lstrip(b"\x55"))
        assert free - used >= 512, (free, used)
        return {"MSP": used, "remaining": free - used}


if __name__ == "__main__":
    image = Path(sys.argv[1])
    names = subprocess.check_output([TOOLS / "arm-none-eabi-nm", image], text=True)
    for symbol in (
        "chSys",
        "chThd",
        "chSch",
        "chVT",
        "chprintf",
        "__vna_runtime_selected",
        "halInit",
        "USBD1",
    ):
        assert symbol not in names, symbol
    assert "embassy_executor" in names and "embassy_usb" in names
    assert "TIM7" in names and "TIM3" in names and "USB" in names
    rom_recovery(image)
    dev = Embassy(image)
    dev.interrupt("TIM7", 0, 18)
    assert dev.word(0x4002101C) & (1 << 23), "USB peripheral clock"
    host = NanoVNA(dev, timeout=30)
    print(host.hello(), dev.stack_use())
    data = host.sweep(14_000_000, 14_350_000, 101)
    assert len(data) == 101
    print(data[0], data[-1], dev.selects)
    assert all(
        abs(row.s11 - 0.5) < 0.0001 and abs(row.s21 - 0.25j) < 0.0001 for row in data
    )
    storage = (
        Path(__file__).resolve().parents[1] / "fixtures/device/F072/storage-area.bin"
    ).read_bytes()
    panel_lite(image, storage, device=Embassy)
