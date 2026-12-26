//! Rectangle meshing of a classified collision tile. Zero is empty; other class
//! values keep independently changing layers from merging. Classes have no game meaning.
use std::collections::HashMap;
pub fn rectangles(classes: &[u8; 1024]) -> Vec<[i32; 4]> {
    let mut rows: HashMap<(i32, i32, u8), usize> = HashMap::new();
    let mut rects: Vec<[i32; 4]> = Vec::new();
    for y in 0..32 {
        let mut current = HashMap::new();
        let mut x = 0;
        while x < 32 {
            let class = classes[(y * 32 + x) as usize];
            if class == 0 {
                x += 1;
                continue;
            }
            let begin = x;
            while x < 32 && classes[(y * 32 + x) as usize] == class {
                x += 1;
            }
            let run = (begin, x - begin, class);
            let i = if let Some(&i) = rows.get(&run) {
                rects[i][3] += 1;
                i
            } else {
                rects.push([begin, y, x - begin, 1]);
                rects.len() - 1
            };
            current.insert(run, i);
        }
        rows = current;
    }
    rects
}
