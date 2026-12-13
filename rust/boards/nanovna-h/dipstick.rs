//! DipStick Lite on the Rust F072 instrument. A synchronous UI event may borrow
//! the board, but never retains Rust data or dispatches another event.
use super::*;
use crate::{peripherals::Pin, spi::Spi};
use vna_core::cal::{self, Standard};
use vna_drivers::lcd::{HPanel, Lcd, Rotation};
use vna_hal::{Flash, workspace::HWorkspace};

pub(super) const BOOT: u32 = 6;
pub(super) const HOST: u32 = 7;
const READY: u32 = 5;
const FAULT: u32 = 8;

pub(super) struct Panel {
    lcd: Lcd<Pin, HPanel>,
    spi: Spi,
    pixels: *mut u16,
    available: bool,
    modal: bool,
    blocking: bool,
    cancelled: bool,
    last_touch: Ticks,
    contact: u8,
    pressed: Ticks,
    repeated: u16,
    last_repeat: Ticks,
}

impl Panel {
    pub(super) fn new(
        reset: Pin,
        mut spi: Spi,
        workspace: &'static mut HWorkspace,
        _: Option<u16>,
        _: bool,
    ) -> Self {
        let mut lcd = Lcd::for_h(reset);
        let available = lcd.init(&mut spi, &BoardClock).is_ok();
        Self {
            lcd,
            spi,
            pixels: workspace.display().as_mut_ptr().cast(),
            available,
            modal: false,
            blocking: false,
            cancelled: false,
            last_touch: Ticks(0),
            contact: 0,
            pressed: Ticks(0),
            repeated: 0,
            last_repeat: Ticks(0),
        }
    }

    fn input(&mut self) -> Option<u32> {
        let (click, held) = rocker::read();
        let now = BoardClock.now();
        if let Some(key) = click {
            self.contact = 0;
            return match key {
                Input::Push => Some(if self.repeated != 0 { 4 } else { 3 }),
                Input::Lever1 if self.repeated == 0 => Some(1),
                Input::Lever2 if self.repeated == 0 => Some(2),
                _ => None,
            };
        }
        if self.contact != held {
            self.contact = held;
            self.pressed = now;
            self.repeated = 0;
        }
        if held == 4 && now.elapsed_since(self.pressed).0 >= Ticks::from_ms(500).0 {
            self.repeated = 1;
        }
        if matches!(held, 2 | 8)
            && now.elapsed_since(self.pressed).0 >= Ticks::from_ms(400).0
            && (self.repeated == 0
                || now.elapsed_since(self.last_repeat).0
                    >= Ticks::from_ms(if self.repeated < 8 { 120 } else { 60 }).0)
        {
            self.last_repeat = now;
            self.repeated = self.repeated.saturating_add(1);
            let key = if held == 2 { 1 } else { 2 };
            return Some(if self.repeated == 1 { key } else { key + 8 });
        }
        if now.elapsed_since(self.last_touch).0 >= Ticks::from_ms(10).0 {
            self.last_touch = now;
            return Some(0);
        }
        None
    }
}

#[repr(C)]
struct Context {
    radio: *mut Radio,
    state: *mut State,
    props: *mut storage::HProperties,
    config: *mut storage::Config,
    samples: *mut [[cal::Sample; H_POINTS]; 2],
    pixels: *mut u16,
}

unsafe extern "C" {
    fn lite_event(ctx: *const core::ffi::c_void, event: u32) -> u32;
}

impl Radio {
    pub(super) fn modal(&self) -> bool {
        self.panel.modal || self.panel.blocking
    }
    pub(super) fn cancelled(&self) -> bool {
        self.panel.cancelled
    }
    pub(super) fn poll_calibration_cancel(&mut self) {
        if self.panel.blocking && rocker::read().0 == Some(Input::Push) {
            self.panel.cancelled = true;
        }
    }
    #[inline(never)]
    pub(super) fn event(&mut self, state: &mut State, event: u32) {
        if !self.panel.available {
            return;
        }
        let raw = core::ptr::from_mut(state);
        // Derive every pointer from the same exclusive borrow. lite_event
        // runs synchronously, no other task accesses these fields.
        let flags = unsafe {
            lite_event(
                core::ptr::from_ref(&Context {
                    radio: self,
                    state: raw,
                    props: &raw mut (*raw).props,
                    config: &raw mut (*raw).config,
                    samples: &raw mut (*raw).measured,
                    pixels: self.panel.pixels,
                })
                .cast(),
                event,
            )
        };
        self.local_running = flags & 1 != 0;
        self.panel.modal = flags & 2 != 0;
    }
    pub(super) fn rocker(&mut self, state: &mut State) {
        if let Some(ev) = self.panel.input() {
            self.event(state, ev);
        }
    }
    pub(super) fn local_point(&mut self, state: &mut State) {
        if self.fault {
            self.initialize();
        }
        let mask = state.reacquire_mask() & !sweep_mask::CH1_MEASURE;
        if !self.fault && sweep::sweep(state, self, true, mask) {
            if finite(state) {
                self.event(state, READY);
            } else {
                self.event(state, FAULT);
            }
        } else if self.fault || state.sweep_point() == 0 {
            self.event(state, FAULT);
        }
        self.system.idle();
    }
}

fn finite(state: &State) -> bool {
    state.measured[0][..state.props.sweep_points as usize]
        .iter()
        .flatten()
        .all(|v| v.is_finite())
}

// SAFETY for callbacks below: lite.c passes the current event's Context, or
// its radio pointer. It suspends access to the borrowed fields for the call.
// The sweep port polls only USB and rocker and cannot reenter the frontend.
#[unsafe(no_mangle)]
unsafe extern "C" fn rust_lcd(
    r: *mut Radio,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    color: i32,
    pixels: *const u16,
) {
    let p = unsafe { &mut (*r).panel };
    if x < 0 || y < 0 || w <= 0 || h <= 0 || x + w > 320 || y + h > 320 {
        return;
    }
    let (x, y, w, h) = (x as u16, y as u16, w as u16, h as u16);
    if pixels.is_null() {
        p.lcd.fill(&mut p.spi, x, y, w, h, color as u16);
    } else if pixels == p.pixels && usize::from(w) * usize::from(h) <= 2048 {
        let slice = unsafe {
            core::slice::from_raw_parts(pixels.cast(), usize::from(w) * usize::from(h) * 2)
        };
        let _ = p.lcd.bulk(&mut p.spi, x, y, w, h, slice);
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn rust_rotate(r: *mut Radio, rot: u8) {
    let p = unsafe { &mut (*r).panel };
    // The retained ST7789 driver numbers the two portrait orientations
    // opposite to DipStick. Match its MADCTL byte so touch stays aligned.
    let rot = if rot & 1 != 0 && p.lcd.controller() == vna_hal::board::DisplayController::St7789 {
        rot ^ 2
    } else {
        rot
    };
    p.lcd.set_rotation(
        &mut p.spi,
        match rot {
            1 => Rotation::Deg90,
            3 => Rotation::Deg270,
            _ => Rotation::Deg0,
        },
    );
}

#[unsafe(no_mangle)]
unsafe extern "C" fn rust_grid(c: &Context) {
    let state = unsafe { &mut *c.state };
    state.update_frequencies(&mut NoDisplay);
    state.invalidate_sweep_capture();
    unsafe {
        (*c.radio).last_scan_mask = 0;
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn rust_frequency(c: &Context, i: u16) -> u32 {
    unsafe { (*c.state).frequency(i) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn rust_slot(c: &Context, slot: u32) -> *const storage::HProperties {
    let Some(addr) = storage::H.slot_address(slot as u16) else {
        return core::ptr::null();
    };
    let r = unsafe { &*c.radio };
    let Ok(image) = r.flash.view(addr, storage::HProperties::SIZE) else {
        return core::ptr::null();
    };
    // The flash view is word-aligned and remains read-only for the lookup.
    let p = image.as_ptr().cast::<storage::HProperties>();
    if storage::HProperties::validate_image(image).is_ok()
        && unsafe { cal::can_apply((*p).calibration_status) }
    {
        p
    } else {
        core::ptr::null()
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn rust_load(c: &Context, slot: u32) -> bool {
    let (r, s) = unsafe { (&mut *c.radio, &mut *c.state) };
    r.last_scan_mask = 0;
    s.invalidate_sweep_capture();
    s.load_properties(&mut r.storage, &r.flash, slot as u16, &mut NoDisplay)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn rust_cancel(c: &Context) {
    let (r, s) = unsafe { (&mut *c.radio, &mut *c.state) };
    if !r
        .storage
        .last_slot()
        .is_some_and(|id| s.load_properties(&mut r.storage, &r.flash, id, &mut NoDisplay))
    {
        s.load_default_properties();
        s.update_frequencies(&mut NoDisplay);
    }
    s.invalidate_sweep_capture();
}

#[unsafe(no_mangle)]
unsafe extern "C" fn rust_save(c: &Context, slot: u32) -> bool {
    let (r, s) = unsafe { (&mut *c.radio, &mut *c.state) };
    slot < 3
        && s.props.calibration_status & cal::APPLY != 0
        && r.storage
            .save_slot(&mut r.flash, slot as u16, &mut s.props)
            .is_ok()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn rust_config(c: &Context) -> bool {
    let (r, s) = unsafe { (&mut *c.radio, &mut *c.state) };
    let mode = BandMode::from_raw(s.config.band_mode.into());
    if mode != r.synth.band_mode() {
        r.synth.set_band_mode(mode);
    }
    r.storage.save_config(&mut r.flash, &mut s.config).is_ok()
}

#[inline(never)]
fn measure(r: &mut Radio, s: &mut State, standard: Option<Standard>) -> bool {
    r.panel.blocking = true;
    r.local_running = false;
    if r.fault {
        r.initialize();
    }
    let ok = !r.fault
        && if let Some(std) = standard {
            sweep::acquire_standard(s, r, std)
        } else {
            let mask = s.reacquire_mask() & !sweep_mask::CH1_MEASURE;
            sweep::sweep(s, r, false, mask)
        };
    r.poll_calibration_cancel();
    rocker::discard_in_progress();
    r.panel.blocking = false;
    s.invalidate_sweep_capture();
    !core::mem::take(&mut r.panel.cancelled) && ok && finite(s)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn rust_standard(c: &Context, kind: u16) -> bool {
    let (r, s) = unsafe { (&mut *c.radio, &mut *c.state) };
    let std = match kind {
        0 => Standard::Load,
        1 => Standard::Open,
        2 => Standard::Short,
        _ => return false,
    };
    if !measure(r, s, Some(std)) {
        return false;
    }
    if std == Standard::Open {
        s.props.calibration_status = 0;
        s.props.calibration_load = 50.0;
    }
    s.props
        .collect(s.props.sweep(), std, &s.measured[0])
        .is_ok()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn rust_finish(c: &Context) -> bool {
    let p = unsafe { &mut *c.props };
    let standards = cal::OPEN | cal::SHORT | cal::LOAD;
    if p.calibration_status & standards != standards {
        return false;
    }
    // A warning may be overridden in Lite, but identical standards cannot
    // define a calibration. Never replace a good slot with a singular solve.
    let [load, open, short, _, _] = &p.calibration_data;
    for i in 0..H_POINTS {
        for (a, b) in [(open[i], short[i]), (open[i], load[i]), (short[i], load[i])] {
            let x = a[0] - b[0];
            let y = a[1] - b[1];
            if x * x + y * y <= 1e-12 {
                return false;
            }
        }
    }
    p.finish(p.sweep()).is_ok()
        && p.calibration_data
            .iter()
            .flatten()
            .flatten()
            .all(|v| v.is_finite())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn rust_cable(c: &Context) -> bool {
    unsafe { measure(&mut *c.radio, &mut *c.state, None) }
}
