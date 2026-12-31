//! Visible geological silhouette, derived from resident edited cells, never a second world.
use crate::{
    terrain::{CHUNK, HEIGHT},
    world::World,
};

pub fn height(world: &World, x: i32, top: i32, bottom: i32) -> i32 {
    let original = world.terrain.surface(x);
    let start = top.min(original).max(0);
    let end = bottom.max(original + 1).min(HEIGHT);
    let mut y = start;
    while y < end {
        let key = (x.div_euclid(CHUNK), y.div_euclid(CHUNK));
        let Some(chunk) = world.chunks.get(&key) else {
            // Unloaded geology is unknown, not an editor-created opening.
            if y >= original {
                return y;
            }
            y = ((y / CHUNK + 1) * CHUNK).min(original);
            continue;
        };
        let stop = ((y / CHUNK + 1) * CHUNK).min(end);
        let column = x.rem_euclid(CHUNK) as usize;
        while y < stop {
            let i = y.rem_euclid(CHUNK) as usize * CHUNK as usize + column;
            let material = chunk.cells[i];
            if chunk.background[i] != 0
                || matches!(
                    crate::catalog::get().behavior(material),
                    1 | 2 | 5 | 6 | 10 | 12
                )
            {
                return y;
            }
            y += 1;
        }
    }
    end
}
