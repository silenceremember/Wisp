//! Wisp's fixed silhouettes, gradients and inner shadow. Input is a Windows
//! COLORREF, output is top-down premultiplied BGRA8.

#[inline]
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Signed distance to the two tangent arcs, including their shared throat and tips.
#[inline]
fn divide(x: f32, y: f32) -> f32 {
    let side = if x < 0.0 { -1.0 } else { 1.0 };
    let vx = x / (1.0 + 0.042 * side);
    let vy = y - 0.5 * side;
    let arc = side * ((vx * vx + vy * vy).sqrt() - 0.5);
    let end_y = y.abs().min((1.0 - y.abs()).abs());
    let mut d = arc.abs().min((x * x + end_y * end_y).sqrt());
    if y.abs() > 1.0 {
        d = d.min(x.abs());
    }
    if arc < 0.0 { -d } else { d }
}

/// Render a square in physical pixels. The accent only affects the colours.
pub(crate) fn shade(size: usize, colorref: u32) -> Vec<u8> {
    if size == 0 {
        return Vec::new();
    }
    let mut pixels = vec![0; size * size * 4];
    let center = 0.5 * size as f32;
    let radius = center - 0.35;
    let inv = radius.recip();
    let (lower_slope, upper_slope, depth) = (0.29, 0.19, 0.20);

    // Blend in straight colour, in output channel order, before resolving coverage.
    let accent = [16, 8, 0].map(|s| ((colorref >> s) & 255u32) as f32 / 255.0);
    let lum = 0.213 * accent[2] + 0.715 * accent[1] + 0.072 * accent[0];
    let t = ((lum - 0.81) / 0.19).clamp(0.0, 1.0);
    let contrast = 0.32 * t * t * (3.0 - 2.0 * t);
    let shadow = [0, 1, 2].map(|i| accent[i] * [0.31, 0.20, 0.22][i] + [0.05, 0.030, 0.028][i]);
    let outside = (radius + 0.71) * (radius + 0.71);
    for (row, line) in pixels.chunks_exact_mut(size * 4).enumerate() {
        let y = row as f32 + 0.5 - center;
        let v = y * inv;
        for (column, out) in line.chunks_exact_mut(4).enumerate() {
            let x = column as f32 + 0.5 - center;
            let r2 = x * x + y * y;
            if r2 >= outside {
                continue;
            }
            let u = x * inv;
            let distance = divide(u, v);
            // Use four quarter-pixel samples only near either boundary.
            let (mut alpha, mut mask) = (1.0, if distance >= 0.0 { 1.0 } else { 0.0 });
            if r2.sqrt() > radius - 0.8 || distance.abs() * radius < 1.1 {
                alpha = 0.0;
                mask = 0.0;
                for qy in [y - 0.25, y + 0.25] {
                    for qx in [x - 0.25, x + 0.25] {
                        let coverage =
                            (0.5 + (radius - (qx * qx + qy * qy).sqrt()) * 2.0).clamp(0.0, 1.0);
                        let d = divide(qx * inv, qy * inv);
                        alpha += coverage;
                        mask += coverage * (0.5 + d * radius * 2.0).clamp(0.0, 1.0);
                    }
                }
                mask /= alpha.max(0.00001);
                alpha *= 0.25;
            }

            let shade = (0.43 + 0.35 * v + 0.24 * u).clamp(0.0, 1.0);
            let fold = (-9.5 * distance.abs()).exp2();
            let lower_t = (contrast + lower_slope * shade + depth * fold).clamp(0.0, 1.0);
            let pearl = (0.47 + 0.56 * u - 0.24 * v).clamp(0.0, 1.0);
            let upper_t = (upper_slope * pearl * pearl).clamp(0.0, 1.0);
            let opacity = 255.0 * alpha;
            for i in 0..3 {
                let lower = mix(accent[i], shadow[i], lower_t);
                let upper = mix(1.0, accent[i], upper_t);
                out[i] = (mix(lower, upper, mask) * opacity).round_ties_even() as u8;
            }
            out[3] = opacity.round_ties_even() as u8;
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wisp_round_outline_is_stationary_and_premultiplied() {
        assert!(shade(0, 0).is_empty());
        for n in [1, 16, 21, 34, 44, 96] {
            let rest = shade(n, 0xf7a6cb);
            assert_eq!(rest.len(), 4 * n * n);
            if n > 1 {
                for corner in [0, n - 1, n * (n - 1), n * n - 1] {
                    assert_eq!(&rest[4 * corner..4 * corner + 4], &[0; 4]);
                }
                assert!(rest.chunks_exact(4).any(|px| (1..255).contains(&px[3])));
            }
            for accent in [0, 0xffffff, 0xf7a6cb, 0x4378fe] {
                let image = shade(n, accent);
                for (i, px) in image.chunks_exact(4).enumerate() {
                    let mirror = (i % n) * n + i / n;
                    assert_eq!(px[3], rest[i * 4 + 3]);
                    assert_eq!(px[3], rest[mirror * 4 + 3]);
                    assert!(px[..3].iter().all(|&c| c <= px[3]));
                }
            }
        }
    }

    #[test]
    fn wisp_resting_silhouettes() {
        let mark = shade(97, 0);
        let light = (24 * 97 + 48) * 4;
        let dark = (72 * 97 + 48) * 4;
        assert!(mark[light] > 200 && mark[dark] < 20);
        assert_eq!((mark[light + 3], mark[dark + 3]), (255, 255));
    }

    #[test]
    fn wisp_colorref_order() {
        let blue = shade(40, 0xff0000);
        let red = shade(40, 0x0000ff);
        let lower = (28 * 40 + 10) * 4;
        assert!(blue[lower] > red[lower] && blue[lower + 2] < red[lower + 2]);
    }
}
