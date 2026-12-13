// Shared F072 and F303 RTC clock selection.
const RCC_BDCR: usize = 0x4002_1020;
const RCC_CSR: usize = 0x4002_1024;
const PWR_CR: usize = 0x4000_7000;

const BDCR_LSEON: u32 = 1 << 0;
const BDCR_LSERDY: u32 = 1 << 1;
const BDCR_LSEBYP: u32 = 1 << 2;
const BDCR_RTCSEL_LSE: u32 = 0b01 << 8;
const BDCR_RTCSEL_LSI: u32 = 0b10 << 8;
const BDCR_RTCSEL_MASK: u32 = 0b11 << 8;
const BDCR_RTCEN: u32 = 1 << 15;
const BDCR_BDRST: u32 = 1 << 16;
/// `STM32_LSEDRV` (mcuconf.h:84): drive value 3 in BDCR bits 4:3.
const LSEDRV_RETAINED: u32 = 3 << 3;
const CSR_LSION: u32 = 1 << 0;
const CSR_LSIRDY: u32 = 1 << 1;

/// Transliteration of `rtc_start_source` (rtc_v2.c:83-96), run on the
/// reset HSI clock before `embassy_stm32::init`. The retained 200 ms
/// sleep becomes a bounded poll: at 8 MHz HSI the loop body is a few
/// cycles, so 300,000 polls always exceed the retained 200 ms attempt
/// and always terminate. On timeout LSI is started exactly as the
/// retained code does (its LSIRDY wait is unbounded there too).
fn start_rtc_source() {
    if rd(RCC_BDCR) & (BDCR_LSEON | BDCR_LSERDY) == (BDCR_LSEON | BDCR_LSERDY) {
        return; // LSE already running (rtc_v2.c:85; bypass is never set here).
    }
    wr(RCC_BDCR, rd(RCC_BDCR) | LSEDRV_RETAINED | BDCR_LSEON);
    for _ in 0..300_000 {
        if rd(RCC_BDCR) & BDCR_LSERDY != 0 {
            return;
        }
    }
    wr(RCC_CSR, rd(RCC_CSR) | CSR_LSION);
    while rd(RCC_CSR) & CSR_LSIRDY == 0 {}
}

fn ls_config(rtc_lse: bool, lse_on: bool, lse_drv_bits: u32) -> embassy_stm32::rcc::LsConfig {
    use embassy_stm32::rcc::{LsConfig, LseConfig, LseDrive, LseMode, RtcClockSource};
    use embassy_stm32::time::Hertz;
    let drive = match lse_drv_bits {
        0 => LseDrive::Low,
        1 => LseDrive::MediumLow,
        2 => LseDrive::MediumHigh,
        _ => LseDrive::High,
    };
    LsConfig {
        rtc: if rtc_lse {
            RtcClockSource::LSE
        } else {
            RtcClockSource::LSI
        },
        lsi: !rtc_lse,
        lse: lse_on.then_some(LseConfig {
            frequency: Hertz(32_768),
            mode: LseMode::Oscillator(drive),
        }),
    }
}

/// Resolve the RTC clock BEFORE `embassy_stm32::init` (plan M1). The
/// HAL's `LsConfig::init` (embassy-stm32 0.6.0 `src/rcc/bd.rs`) pulses
/// `BDRST` whenever BDCR does not already match the requested config
/// and then waits for LSERDY without a bound, so this function leaves
/// BDCR in its final state and returns the matching `LsConfig`; the
/// HAL then takes its early "BDCR ok" return and touches nothing.
///
/// Warm boot (RTCEN set, RTCSEL is LSE or LSI, that source ready):
/// preserve the running source and every retained BDCR bit; no LSE
/// re-attempt and no `BDRST`, so the calendar and `BKP0R..4R` survive.
/// Fresh domain: the retained sequence (rtc_v2.c:104-121) — bounded
/// LSE attempt, LSI on timeout, one `BDRST` only because the fresh
/// domain's RTCSEL/RTCEN do not yet match, source restarted after it.
pub fn resolve_rtc_clock() -> embassy_stm32::rcc::LsConfig {
    // PWR clock + backup-domain access (rtc_v2.c:109 `PWR->CR |= DBP`;
    // the retained HAL had already enabled the PWR clock itself).
    wr(RCC_APB1ENR, rd(RCC_APB1ENR) | (1 << 28));
    wr(PWR_CR, rd(PWR_CR) | (1 << 8));

    let bdcr = rd(RCC_BDCR);
    let sel = bdcr & BDCR_RTCSEL_MASK;
    let warm = bdcr & BDCR_RTCEN != 0
        && ((sel == BDCR_RTCSEL_LSE && bdcr & BDCR_LSERDY != 0)
            || (sel == BDCR_RTCSEL_LSI && rd(RCC_CSR) & CSR_LSIRDY != 0));
    if warm {
        return ls_config(
            sel == BDCR_RTCSEL_LSE,
            bdcr & BDCR_LSEON != 0 && bdcr & BDCR_LSEBYP == 0,
            (bdcr >> 3) & 3,
        );
    }

    start_rtc_source();
    let want = if rd(RCC_BDCR) & BDCR_LSERDY != 0 {
        BDCR_RTCSEL_LSE
    } else {
        BDCR_RTCSEL_LSI
    } | BDCR_RTCEN;
    if rd(RCC_BDCR) & (BDCR_RTCSEL_MASK | BDCR_RTCEN) != want {
        // resetBCDR (rtc_v2.c:98-102): fresh domain only (see above).
        wr(RCC_BDCR, BDCR_BDRST);
        wr(RCC_BDCR, 0);
        start_rtc_source();
        wr(RCC_BDCR, rd(RCC_BDCR) | want);
    }
    // Both fresh outcomes end with LSEON set at the retained drive
    // (rtc_start_source ran last), matching this config.
    ls_config(want & BDCR_RTCSEL_MASK == BDCR_RTCSEL_LSE, true, 3)
}
