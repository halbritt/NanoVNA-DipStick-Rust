//! A single foreground owner serializes RF switching, DipStick and flash.
//! Only individual points borrow the receiver. The separate CDC executor
//! can answer HELLO/BUSY even inside modal calibration and touch routines.
use crate::{
    dsp, frequency,
    hardware::{self, Radio},
    serial::{CANCELLED, MODAL, REQUEST, RESPONSE, Reply},
};
use core::{ffi::c_void, sync::atomic::Ordering};
use embassy_time::Timer;
use vna_core::{
    cal::{ErrorTerms, Grid, Sample},
    headless::{self as wire, Error, Operation},
};

unsafe extern "C" {
    fn fv_ui_init(context: *mut c_void, flags: i32);
    fn fv_frequency(index: u16) -> u32;
    fn fv_count() -> u16;
    fn fv_input(context: *mut c_void, completed: i32) -> i32;
    fn fv_store(index: u16, sample: *const f32);
    fn fv_terms(hz: u32, terms: *mut f32) -> i32;
    fn fv_status(fields: *mut u32);
    fn fv_modal() -> i32;
}

// C borrows the radio only during fv_input/fv_ui_init. There are no pending
// Rust frequency changes when entering C. Calibration uses longer windows.
#[unsafe(no_mangle)]
unsafe extern "C" fn fv_sync(context: *mut c_void, hz: u32, n: u32, out: *mut Sample) -> i32 {
    let radio = unsafe { &mut *context.cast::<Radio>() };
    let Some(ms) = radio.tune(hz) else { return 0 };
    hardware::wait(ms);
    let Some([s11, _]) = radio.measure(n as usize, false) else {
        return 0;
    };
    unsafe { out.write(s11) };
    1
}
#[unsafe(no_mangle)]
unsafe extern "C" fn fv_correct(sample: *mut Sample, terms: *const [Sample; 3]) {
    let mut all: ErrorTerms = Default::default();
    unsafe {
        all[..3].copy_from_slice(&*terms);
        sample.write(dsp::correct(sample.read(), &all));
    }
}

fn input(r: &mut Radio, complete: bool) -> bool {
    MODAL.store(true, Ordering::Release);
    let changed = unsafe { fv_input(core::ptr::from_mut(r).cast(), i32::from(complete)) != 0 };
    MODAL.store(unsafe { fv_modal() != 0 }, Ordering::Release);
    changed
}
fn status() -> [u32; 5] {
    let mut words = [0; 5];
    unsafe {
        fv_status(words.as_mut_ptr());
    }
    words
}
async fn point(r: &mut Radio, hz: u32, both: bool, calibrate: bool) -> Result<[Sample; 2], Error> {
    let ms = r.tune(hz).ok_or(Error::Acquisition)?;
    Timer::after_millis(ms).await;
    let mut v = r.measure(900, both).ok_or(Error::Acquisition)?;
    let mut terms: ErrorTerms = Default::default();
    if calibrate && unsafe { fv_terms(hz, terms.as_mut_ptr().cast()) != 0 } {
        v[0] = dsp::correct(v[0], &terms);
    }
    Ok(v)
}

async fn scan(r: &mut Radio, id: u16, g: Grid) -> Result<u16, Error> {
    let [_, bits, start, stop, count] = status();
    let apply = bits & 0x100 != 0 && count > 0 && g.start >= start && g.stop <= stop;
    let mut mask = 3; // S11 and S21. The onboard kit provides reflection terms only.
    if apply {
        mask |= 0x20;
        if g.start != start || g.stop != stop || u32::from(g.points) != count {
            mask |= 0x40;
        }
    }
    for first in (0..g.points).step_by(8) {
        let mut data = Reply::new(wire::DATA, id);
        data.put(&first.to_le_bytes());
        for i in first..(first + 8).min(g.points) {
            if CANCELLED.load(Ordering::Acquire) || input(r, false) {
                return Err(Error::Busy);
            }
            let hz = frequency(g, i);
            let samples = point(r, hz, true, apply).await?;
            data.put(&hz.to_le_bytes());
            for value in samples.into_iter().flatten() {
                data.put(&value.to_le_bytes());
            }
        }
        RESPONSE.send(data).await;
    }
    Ok(mask)
}
pub async fn run() -> ! {
    let (mut radio, flags) = Radio::start();
    unsafe {
        fv_ui_init((&raw mut radio).cast(), flags);
    }
    MODAL.store(false, Ordering::Release);
    let mut index = 0;
    let mut last = (0, 0);
    loop {
        if let Ok(req) = REQUEST.try_receive() {
            let id = req.id;
            let reply = match req.operation {
                Ok(Operation::CalStatus) => Reply::status(id, status(), last.0, last.1),
                Ok(Operation::Sweep(grid)) if unsafe { fv_modal() == 0 } => {
                    index = 0;
                    match scan(&mut radio, id, grid).await {
                        Ok(mask) => {
                            last = (id, mask);
                            let mut done = Reply::new(wire::DONE, id);
                            done.put(&grid.points.to_le_bytes());
                            done
                        }
                        Err(err) => Reply::error(id, err),
                    }
                }
                Ok(Operation::Sweep(_)) => Reply::error(id, Error::Busy),
                _ => Reply::error(id, Error::Unsupported),
            };
            RESPONSE.send(reply).await;
        }
        let count = unsafe { fv_count() };
        let mut complete = false;
        if count > 0 && index < count {
            let hz = unsafe { fv_frequency(index) };
            if let Ok([s11, _]) = point(&mut radio, hz, false, true).await {
                unsafe {
                    fv_store(index, s11.as_ptr());
                }
                index += 1;
                complete = index == count;
            } else {
                index = 0;
                Timer::after_millis(5).await;
            }
        } else {
            index = 0;
            Timer::after_millis(5).await;
        }
        if input(&mut radio, complete) || complete {
            index = 0;
        }
    }
}
