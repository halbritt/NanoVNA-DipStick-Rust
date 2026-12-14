//! Only this task handles CDC. It cannot enter the UI or touch the RF hardware.
use crate::LIMITS;
use core::sync::atomic::{AtomicBool, Ordering};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use embassy_time::{Duration, Instant, Timer};
use vna_core::headless::{self as wire, Error, Operation, Request};

unsafe extern "C" {
    fn fv_connected() -> i32;
    fn buttons() -> i32;
    fn fv_read(buffer: *mut u8) -> i32;
    fn fv_write(buffer: *const u8, n: u16) -> i32;
}
pub static REQUEST: Channel<CriticalSectionRawMutex, Request, 1> = Channel::new();
pub static RESPONSE: Channel<CriticalSectionRawMutex, Reply, 2> = Channel::new();
pub static MODAL: AtomicBool = AtomicBool::new(true);
pub static CANCELLED: AtomicBool = AtomicBool::new(false);
pub struct Reply {
    pub kind: u8,
    pub id: u16,
    pub len: usize,
    pub buf: [u8; wire::MAX_PAYLOAD],
}
impl Reply {
    pub fn new(kind: u8, id: u16) -> Self {
        Self {
            kind,
            id,
            len: 0,
            buf: [0; wire::MAX_PAYLOAD],
        }
    }
    pub fn put(&mut self, bytes: &[u8]) {
        self.buf[self.len..self.len + bytes.len()].copy_from_slice(bytes);
        self.len += bytes.len();
    }
    pub fn error(id: u16, error: Error) -> Self {
        let mut r = Self::new(wire::ERROR, id);
        r.put(&[error as u8]);
        r
    }
    pub fn status(id: u16, cal: [u32; 5], scan_id: u16, mask: u16) -> Self {
        let mut r = Self::new(wire::CAL_STATUS_REPLY, id);
        r.put(&(cal[0] as u16).to_le_bytes());
        r.put(&(cal[1] as u16).to_le_bytes());
        r.put(&cal[2].to_le_bytes());
        r.put(&cal[3].to_le_bytes());
        r.put(&(cal[4] as u16).to_le_bytes());
        r.put(&scan_id.to_le_bytes());
        r.put(&mask.to_le_bytes());
        r
    }
    async fn send(&self) -> bool {
        let mut frame = [0; wire::MAX_WIRE];
        let n = wire::encode(self.kind, self.id, &self.buf[..self.len], &mut frame).unwrap();
        let deadline = Instant::now() + Duration::from_millis(300);
        for packet in frame[..n].chunks(64) {
            while !cortex_m::interrupt::free(|_| unsafe {
                fv_write(packet.as_ptr(), packet.len() as u16) != 0
            }) {
                if Instant::now() >= deadline || !connected() {
                    return false;
                }
                Timer::after_millis(1).await;
            }
        }
        true
    }
}
fn connected() -> bool {
    cortex_m::interrupt::free(|_| unsafe { fv_connected() != 0 })
}

#[embassy_executor::task]
pub async fn link() {
    let mut decoder = wire::Decoder::new();
    let mut packet = [0; 64];
    let mut busy = false;
    let mut keys = crate::keys::Keys::default();
    loop {
        Timer::after_millis(1).await;
        keys.tick(unsafe { buttons() } as u8);
        if !connected() {
            decoder.reset();
            if busy {
                CANCELLED.store(true, Ordering::Release);
            }
        }
        while let Ok(r) = RESPONSE.try_receive() {
            if !CANCELLED.load(Ordering::Acquire) && !r.send().await {
                CANCELLED.store(true, Ordering::Release);
            }
            if r.kind != wire::DATA {
                busy = false;
            }
        }
        if !connected() {
            continue;
        }
        let n = cortex_m::interrupt::free(|_| unsafe { fv_read(packet.as_mut_ptr()) }) as usize;
        for &b in &packet[..n] {
            let Some(req) = decoder.push_with_limits(b, LIMITS) else {
                continue;
            };
            let id = req.id;
            let reply = match req.operation {
                Err(e) => Reply::error(id, e),
                Ok(Operation::Hello) => {
                    let mut r = Reply::new(wire::HELLO_REPLY, id);
                    r.put(&LIMITS.points.to_le_bytes());
                    r.put(
                        concat!(
                            "FV2-RevD-Rust-",
                            env!("CARGO_PKG_VERSION"),
                            " Embassy S21-raw"
                        )
                        .as_bytes(),
                    );
                    r
                }
                Ok(Operation::RockerStatus) => {
                    let mut r = Reply::new(wire::ROCKER_STATUS_REPLY, id);
                    r.put(&keys.encode(MODAL.load(Ordering::Acquire)));
                    r
                }
                _ if busy || MODAL.load(Ordering::Acquire) => Reply::error(id, Error::Busy),
                _ => {
                    CANCELLED.store(false, Ordering::Release);
                    if REQUEST.try_send(req).is_ok() {
                        busy = true;
                        continue;
                    }
                    Reply::error(id, Error::Busy)
                }
            };
            let _ = reply.send().await;
        }
    }
}
