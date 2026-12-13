"""Run the original Rev.D tuning code on the host with only the GPIO writes replaced."""

from pathlib import Path
import subprocess
import sys
import tempfile

source = Path("../../../NANOVNA_F_V2/rf.c").read_text()


def part(start, end):
    return source[source.index(start) : source.index(end, source.index(start))]


test = r"""
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
static int delay;
static void delay_ms(int ms) { delay += ms; }
static int si_wn(uint8_t reg, const uint8_t *data, int n) {
    printf("S %u ", reg);
    while (n--) printf("%02x", *data++);
    puts("");
    return 1;
}
static void hmc_write(int ch, uint8_t reg, uint32_t val) {
    printf("H %d %u %u\n", ch, reg, val);
}
static void sw_source(uint32_t f) { printf("B %d\n", f >= 135000000); }
"""
test += part("#define XTAL", "/* ---------------- Si5351")
test += part("static int si_w(", "#ifdef DT_FV2_REVC")
test += part("static void hmc_setup", "static void hmc_init")
test += part("void rf_set_freq", "void rf_measure(")
test += r"""
int main(int argc, char **argv) {
    si_init();
    for(int ch=0; ch<2; ch++) { hmc_setup(ch); hmc_on[ch]=1; }
    for(int i=1; i<argc; i++) {
        delay=0;
        rf_set_freq(strtoul(argv[i],0,10));
        printf("W %d\n",delay);
    }
}
"""
with tempfile.TemporaryDirectory() as directory:
    exe = Path(directory, "reference")
    subprocess.run(["cc", "-x", "c", "-", "-o", exe], input=test, text=True, check=True)
    subprocess.run([exe, *sys.argv[1:]], check=True)
