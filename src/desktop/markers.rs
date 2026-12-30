//! Original abstract grid markers. No game assets or map data.
use super::{MAP_TILE_BYTES, TILE_MAPS};
const fn markers() -> [u8; MAP_TILE_BYTES * TILE_MAPS.len()] {
    let mut pixels = [0; MAP_TILE_BYTES * TILE_MAPS.len()];
    let mut i = 0;
    while i < TILE_MAPS.len() {
        let mut y = 0;
        while y < 30 {
            let mut x = 0;
            while x < 40 {
                let col = (x + 2 * i) % 13;
                let row = (y + i * 3) % 11;
                let route = (x * (i % 3 + 1) + 2 * y + 7 * i) % 49;
                let dx = x as i32 - 10 - (i as i32 * 7) % 21;
                let dy = y as i32 - 8 - (i as i32 * 5) % 14;
                let d = dx.abs() + dy.abs();
                let color = if d < 3 || d == 6 {
                    [158, 228, 188]
                } else if d < 6 {
                    [32, 44, 37]
                } else if route < 3 {
                    [89, 117, 99]
                } else if col < 2 || row < 2 {
                    [39, 51, 43]
                } else {
                    [58, 72, 61]
                };
                let k = i * MAP_TILE_BYTES + 4 * (y * 40 + x);
                pixels[k] = color[0];
                pixels[k + 1] = color[1];
                pixels[k + 2] = color[2];
                pixels[k + 3] = 255;
                x += 1;
            }
            y += 1;
        }
        i += 1;
    }
    pixels
}
pub(super) static TILES: [u8; MAP_TILE_BYTES * TILE_MAPS.len()] = markers();
