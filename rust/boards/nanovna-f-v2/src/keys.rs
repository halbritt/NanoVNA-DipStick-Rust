//! Passive contact telemetry. DipStick remains the only consumer of UI events.
#[derive(Default)]
pub struct Keys {
    raw: u8,
    stable: u8,
    age: [u8; 3],
    transitions: [u16; 3],
    releases: [u16; 3],
    bounced: u16,
}
impl Keys {
    pub fn tick(&mut self, contacts: u8) {
        for i in 0..3 {
            let bit = 1 << i;
            if (self.raw ^ contacts) & bit != 0 {
                self.transitions[i] = self.transitions[i].wrapping_add(1);
                if (self.raw ^ self.stable) & bit != 0 {
                    self.bounced = self.bounced.wrapping_add(1);
                }
                self.age[i] = 0;
            } else if self.age[i] < 10 {
                self.age[i] += 1;
                if self.age[i] == 10 && (contacts ^ self.stable) & bit != 0 {
                    self.stable ^= bit;
                    if contacts & bit == 0 {
                        self.releases[i] = self.releases[i].wrapping_add(1);
                    }
                }
            }
        }
        self.raw = contacts;
    }
    pub fn encode(&self, modal: bool) -> [u8; 16] {
        let mut data = [0; 16];
        data[0] = self.raw << 1;
        data[1] = if modal { 2 } else { 1 };
        for (out, value) in data[2..].as_chunks_mut::<2>().0.iter_mut().zip(
            self.transitions
                .into_iter()
                .chain(self.releases)
                .chain([self.bounced]),
        ) {
            out.copy_from_slice(&value.to_le_bytes());
        }
        data
    }
}
