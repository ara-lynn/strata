//! Exact transport of 16 five-bit contact levels plus validity through four f32s.
//! Each word is at most 24 bits, avoiding NaN payloads and float precision loss.
#[derive(Clone, Copy, Debug, Default)]
pub struct Packet(pub [u32; 4]);
impl Packet {
    pub fn level(self, index: usize) -> Option<u8> {
        if index >= 16 || self.0[3] & (1 << (index + 8)) == 0 {
            return None;
        }
        let bit = index * 5;
        let word = bit / 24;
        let shift = bit % 24;
        let mut value = self.0[word] >> shift;
        if shift > 19 {
            value |= self.0[word + 1] << (24 - shift);
        }
        Some((value & 31) as u8)
    }
    pub fn set(&mut self, index: usize, level: Option<u8>) {
        assert!(index < 16);
        let bit = index * 5;
        let word = bit / 24;
        let shift = bit % 24;
        let value = u32::from(level.unwrap_or(0).min(31));
        self.0[word] = (self.0[word] & !(31 << shift)) | ((value << shift) & 0xffffff);
        if shift > 19 {
            let mask = 31 >> (24 - shift);
            self.0[word + 1] = (self.0[word + 1] & !mask) | (value >> (24 - shift));
        }
        self.0[3] &= !(1 << (index + 8));
        if level.is_some() {
            self.0[3] |= 1 << (index + 8);
        }
    }
}
#[derive(Clone, Copy)]
struct Slot {
    key: [i32; 2],
    tick: Option<u64>,
    requested: Option<u64>,
    packet: Packet,
}
impl Default for Slot {
    fn default() -> Self {
        Self {
            key: [i32::MIN; 2],
            tick: None,
            requested: None,
            packet: Packet::default(),
        }
    }
}
#[derive(Default)]
pub struct Atlas {
    slots: Vec<Slot>,
}
impl Atlas {
    fn slot(key: [i32; 2]) -> usize {
        (key[1].rem_euclid(256) * 256 + key[0].rem_euclid(256)) as usize
    }
    pub fn get(&self, key: [i32; 2], tick: u64, max_age: u64) -> Option<Packet> {
        let s = self.slots.get(Self::slot(key))?;
        (s.key == key && s.tick.is_some_and(|t| t <= tick && tick - t <= max_age))
            .then_some(s.packet)
    }
    fn entry(&mut self, key: [i32; 2]) -> &mut Slot {
        if self.slots.is_empty() {
            self.slots.resize(65536, Slot::default());
        }
        let s = &mut self.slots[Self::slot(key)];
        if s.key != key {
            *s = Slot {
                key,
                ..Default::default()
            };
        }
        s
    }
    pub fn request(&mut self, key: [i32; 2], tick: u64, retry_after: u64) -> bool {
        let s = self.entry(key);
        // The adapter supplies its retry interval; time units and transport are external.
        if s.requested
            .is_some_and(|t| t <= tick && tick - t < retry_after.max(1))
        {
            return false;
        }
        s.requested = Some(tick);
        true
    }
    pub fn accept(&mut self, key: [i32; 2], tick: u64, packet: Packet) {
        let s = self.entry(key);
        if s.tick.is_none_or(|t| tick >= t) {
            s.tick = Some(tick);
            s.packet = packet;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_levels_validity_and_float_transport_are_exact() {
        for level in 0..32 {
            let mut p = Packet::default();
            for i in 0..16 {
                p.set(i, Some((level + i as u8) % 32));
            }
            let p = Packet(p.0.map(|v| (v as f32) as u32));
            for i in 0..16 {
                assert_eq!(p.level(i), Some((level + i as u8) % 32));
            }
            for i in 0..16 {
                let mut q = p;
                q.set(i, None);
                for k in 0..16 {
                    assert_eq!(q.level(k), if k == i { None } else { p.level(k) });
                }
                assert!(q.0.iter().all(|&v| v <= 0xffffff));
            }
        }
    }
    #[test]
    fn bounded_atlas_rejects_aliases_stale_and_future_samples() {
        let mut a = Atlas::default();
        let mut p = Packet::default();
        p.set(0, Some(21));
        assert!(a.request([-1, 2], 10, 2));
        assert!(!a.request([-1, 2], 10, 2));
        assert!(!a.request([-1, 2], 11, 2));
        assert!(a.request([-1, 2], 12, 2));
        a.accept([-1, 2], 10, p);
        assert_eq!(a.get([-1, 2], 12, 6).unwrap().level(0), Some(21));
        assert!(a.get([-1, 2], 9, 6).is_none());
        assert!(a.get([-1, 2], 17, 6).is_none());
        a.accept([-1, 2], 9, Packet::default());
        assert_eq!(a.get([-1, 2], 12, 6).unwrap().level(0), Some(21));
        a.request([255, 2], 12, 2);
        assert!(a.get([-1, 2], 12, 6).is_none());
        assert_eq!(a.slots.len(), 65536);
    }
}
