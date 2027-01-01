//! Bounded background preview of an unsaved material. Never blocks the render thread.
use strata_native::stone_structure::Profile;
#[derive(Clone, Copy, PartialEq)]
pub struct Key {
    pub color: [u8; 3],
    pub pattern: Option<Profile>,
    pub texture: strata_native::cut_texture::CutTexture,
}
pub struct Preview {
    tx: Option<std::sync::mpsc::SyncSender<Key>>,
    rx: std::sync::mpsc::Receiver<(Key, Vec<egui::Color32>)>,
    sent: Option<Key>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Default for Preview {
    fn default() -> Self {
        let (tx, requests) = std::sync::mpsc::sync_channel::<Key>(1);
        let (results, rx) = std::sync::mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("material-pattern-preview".into())
            .spawn(move || {
                while let Ok(key) = requests.recv() {
                    let pattern = key.pattern.filter(|p| p.enabled).map(|p| p.compile());
                    let samples: Vec<_> = (0..80)
                        .flat_map(|y| {
                            (0..120).map(move |x| {
                                if let Some(p) = pattern {
                                    p.surface([x, y], 137, key.color)
                                } else if key.texture.active() {
                                    key.texture.surface(
                                        [x, y],
                                        137,
                                        key.color,
                                        |_| 8.0,
                                        |p| p[0] >= 0 && p[0] < 120 && p[1] >= 0 && p[1] < 80,
                                    )
                                } else {
                                    let noise = ((x * 37 + y * 53 + x * y * 11) % 17) as i16 - 8;
                                    let c = key
                                        .color
                                        .map(|b| (i16::from(b) + noise).clamp(0, 255) as u8);
                                    (
                                        (u32::from(c[0]) << 16)
                                            | (u32::from(c[1]) << 8)
                                            | u32::from(c[2]),
                                        1.0,
                                    )
                                }
                            })
                        })
                        .collect();
                    let colors = (0usize..9600)
                        .map(|i| {
                            let x = i % 120;
                            let y = i / 120;
                            let c = samples[i].0;
                            let light = if pattern.is_some() || key.texture.active() {
                                let dx = samples[y * 120 + (x + 1).min(119)].1
                                    - samples[y * 120 + x.saturating_sub(1)].1;
                                let dy = samples[(y + 1).min(79) * 120 + x].1
                                    - samples[y.saturating_sub(1) * 120 + x].1;
                                let nx = -dx * 4.0;
                                let ny = -dy * 4.0;
                                let dot = (nx * (-0.45) + ny * (-0.6) + 0.66)
                                    / (nx * nx + ny * ny + 1.0).sqrt();
                                0.65 + 0.5 * dot.max(0.0)
                            } else {
                                1.0
                            };
                            let rgb = [(c >> 16) as u8, (c >> 8) as u8, c as u8]
                                .map(|v| (f32::from(v) * light).clamp(0.0, 255.0) as u8);
                            egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2])
                        })
                        .collect();
                    // Only a busy job and one queued request can finish between UI polls.
                    if results.send((key, colors)).is_err() {
                        break;
                    }
                }
            })
            .expect("preview worker");
        Self {
            tx: Some(tx),
            rx,
            sent: None,
            thread: Some(thread),
        }
    }
}
impl Preview {
    pub fn poll(&mut self, key: Key) -> Option<Vec<egui::Color32>> {
        let mut result = None;
        while let Ok((ready, colors)) = self.rx.try_recv() {
            if ready == key {
                result = Some(colors);
            } else if self.sent == Some(ready) {
                self.sent = None;
            }
        }
        if self.sent != Some(key) && self.tx.as_ref().unwrap().try_send(key).is_ok() {
            self.sent = Some(key);
        }
        result
    }
}
impl Drop for Preview {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coalesced_requests_eventually_display_the_latest_pattern() {
        let mut preview = Preview::default();
        let mut key = Key {
            color: [90, 120, 100],
            pattern: Some(Profile::default()),
            texture: Default::default(),
        };
        for seed in 0..30 {
            key.pattern.as_mut().unwrap().seed = seed;
            preview.poll(key);
        }
        let start = std::time::Instant::now();
        loop {
            if let Some(colors) = preview.poll(key) {
                assert_eq!(colors.len(), 9600);
                break;
            }
            assert!(
                start.elapsed() < std::time::Duration::from_secs(3),
                "latest preview was dropped"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
}
