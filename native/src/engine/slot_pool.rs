//! Generation-tagged leases. A stale GPU event cannot release a reused slot.
pub struct SlotPool<T> {
    slots: Vec<Slot<T>>,
    free: Vec<usize>,
    len: usize,
}
impl<T> Default for SlotPool<T> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
            len: 0,
        }
    }
}
struct Slot<T> {
    generation: u16,
    value: Option<T>,
}
impl<T> SlotPool<T> {
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.slots.iter().filter_map(|s| s.value.as_ref())
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn high_water(&self) -> usize {
        self.slots.len()
    }
    pub fn insert(&mut self, value: T, capacity: usize) -> Result<u32, T> {
        let index = if let Some(i) = self.free.pop() {
            i
        } else {
            if self.slots.len() >= capacity.min(65535) {
                return Err(value);
            }
            self.slots.push(Slot {
                generation: 1,
                value: None,
            });
            self.slots.len() - 1
        };
        let s = &mut self.slots[index];
        s.value = Some(value);
        self.len += 1;
        Ok((u32::from(s.generation) << 16) | (index as u32 + 1))
    }
    pub fn index(ticket: u32) -> Option<usize> {
        ((ticket & 65535) != 0).then(|| (ticket & 65535) as usize - 1)
    }
    pub fn get(&self, ticket: u32) -> Option<&T> {
        let s = self.slots.get(Self::index(ticket)?)?;
        if u32::from(s.generation) == ticket >> 16 {
            s.value.as_ref()
        } else {
            None
        }
    }
    pub fn take(&mut self, ticket: u32) -> Option<T> {
        let i = Self::index(ticket)?;
        let s = self.slots.get_mut(i)?;
        if u32::from(s.generation) != ticket >> 16 {
            return None;
        }
        let value = s.value.take()?;
        self.len -= 1;
        // Retire rather than alias an ancient event after generation wrap.
        if s.generation < u16::MAX {
            s.generation += 1;
            self.free.push(i);
        }
        Some(value)
    }
}
