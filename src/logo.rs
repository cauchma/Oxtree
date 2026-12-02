//! Oxtree logo, drawn procedurally: window / taskbar icon without an image
//! decoder or an extra dependency. Same motif as `assets/logo.svg`: a trunk
//! with a branch joining it, three nodes, on a dark rounded square.
//!
//! No dependency on the rest of the crate: `examples/installer_files.rs`
//! includes this file to draw the installer's `.ico`.

const BG: [f32; 3] = [14.0, 16.0, 20.0];
const FG: [f32; 3] = [240.0, 136.0, 62.0];
/// Supersampling per axis (anti-aliasing).
const SS: usize = 4;

/// Distance from `p` to the segment `a`-`b`.
fn seg(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    };
    let (cx, cy) = (a.0 + t * dx, a.1 + t * dy);
    ((p.0 - cx).powi(2) + (p.1 - cy).powi(2)).sqrt()
}

fn bezier(t: f32, p: [(f32, f32); 4]) -> (f32, f32) {
    let u = 1.0 - t;
    let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
    (
        w[0] * p[0].0 + w[1] * p[1].0 + w[2] * p[2].0 + w[3] * p[3].0,
        w[0] * p[0].1 + w[1] * p[1].1 + w[2] * p[2].1 + w[3] * p[3].1,
    )
}

/// Is `p` (in a 0..24 grid) inside the rounded square?
fn in_square(p: (f32, f32)) -> bool {
    let r = 5.0;
    let (cx, cy) = (p.0.clamp(r, 24.0 - r), p.1.clamp(r, 24.0 - r));
    (p.0 - cx).powi(2) + (p.1 - cy).powi(2) <= r * r
}

/// Is `p` on the drawing (nodes and links, 24 grid)?
fn on_ink(p: (f32, f32)) -> bool {
    let nodes = [(7.0, 5.5), (7.0, 18.5), (17.0, 9.0)];
    if nodes
        .iter()
        .any(|n| ((p.0 - n.0).powi(2) + (p.1 - n.1).powi(2)).sqrt() <= 2.6)
    {
        return true;
    }
    let half = 0.95;
    if seg(p, (7.0, 5.5), (7.0, 18.5)) <= half {
        return true;
    }
    let curve = [(17.0, 9.0), (17.0, 14.5), (12.0, 14.0), (7.0, 16.0)];
    (0..=24).any(|i| {
        let q = bezier(i as f32 / 24.0, curve);
        ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt() <= half + 0.15
    })
}

/// RGBA pixels (row-major, `size` × `size`).
pub fn rgba(size: u32) -> Vec<u8> {
    let n = size as usize;
    let mut out = Vec::with_capacity(n * n * 4);
    let scale = 24.0 / n as f32;
    for y in 0..n {
        for x in 0..n {
            let (mut cover, mut ink) = (0usize, 0usize);
            for sy in 0..SS {
                for sx in 0..SS {
                    let p = (
                        (x as f32 + (sx as f32 + 0.5) / SS as f32) * scale,
                        (y as f32 + (sy as f32 + 0.5) / SS as f32) * scale,
                    );
                    if in_square(p) {
                        cover += 1;
                        if on_ink(p) {
                            ink += 1;
                        }
                    }
                }
            }
            let total = (SS * SS) as f32;
            if cover == 0 {
                out.extend_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            let k = ink as f32 / cover as f32;
            for c in 0..3 {
                out.push((BG[c] + (FG[c] - BG[c]) * k).round() as u8);
            }
            out.push((cover as f32 / total * 255.0).round() as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_and_shape() {
        let px = rgba(32);
        assert_eq!(px.len(), 32 * 32 * 4);
        // Corner transparent, centre opaque.
        assert_eq!(px[3], 0);
        let mid = (16 * 32 + 16) * 4;
        assert_eq!(px[mid + 3], 255);
        // Some orange ink exists.
        assert!(px.chunks(4).any(|p| p[0] > 200 && p[3] == 255));
    }
}
