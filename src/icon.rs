//! The app icon (docs/logo/anemos-icon.svg), drawn in code so the window
//! and Dock can show it without an image decoder: three luminous gusts of wind
//! drifting through a soft cloud of light, on the sci-fi skin's void navy.

use std::f32::consts::TAU;

/// Waves: (baseline y, amplitude, wavelength, phase, stroke width, colour).
const WAVES: [(f32, f32, f32, f32, f32, u32); 3] = [
    (214.0, 34.0, 300.0, 0.0, 13.0, 0x00E5FF),
    (262.0, 26.0, 220.0, 70.0, 10.0, 0x00FFCC),
    (306.0, 20.0, 170.0, 30.0, 8.0, 0x8A7DFF),
];

/// The icon as `n`×`n` straight-alpha RGBA.
pub fn rgba(n: u32) -> Vec<u8> {
    let k = 512.0 / n as f32; // icon units per pixel
    let cov = |d: f32| (0.5 - d / k).clamp(0.0, 1.0);
    let hex = |c: u32| [(c >> 16) as f32, ((c >> 8) & 255) as f32, (c & 255) as f32];
    let lerp = |a: [f32; 3], b: [f32; 3], t: f32| {
        [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t.clamp(0.0, 1.0))
    };
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for py in 0..n {
        for px in 0..n {
            let (x, y) = ((px as f32 + 0.5) * k, (py as f32 + 0.5) * k);
            // rounded square, 16..496 with corner radius 108
            let (qx, qy) = ((x - 256.0).abs() - 132.0, (y - 256.0).abs() - 132.0);
            let sq = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - 108.0;
            let mut c = lerp(hex(0x122238), hex(0x070B13), (y - 16.0) / 480.0);
            // the cloud: a wide soft glow behind the waves
            let cloud = (-((x - 256.0) / 190.0).powi(2) - ((y - 262.0) / 110.0).powi(2)).exp();
            c = lerp(c, hex(0x1B4A7A), 0.55 * cloud);
            // rim highlight
            c = lerp(c, hex(0x5A8FC8), 0.35 * cov((sq + 1.5).abs() - 1.0));

            for (y0, amp, len, phase, w, col) in WAVES {
                let t = (x - 256.0 + phase) / len * TAU;
                let slope = amp * TAU / len * t.cos();
                let d = (y - (y0 + amp * t.sin())).abs() / (1.0 + slope * slope).sqrt() - w * 0.5;
                let fade = (1.0 - ((x - 256.0) / 200.0).powi(4)).clamp(0.0, 1.0);
                let glow = (-(d.max(0.0) / 16.0).powi(2)).exp() * (1.0 - cov(d));
                c = lerp(c, hex(col), fade * 0.45 * glow);
                c = lerp(c, lerp(hex(col), [255.0; 3], 0.35), fade * cov(d));
            }
            let a = cov(sq);
            out.extend_from_slice(&[c[0] as u8, c[1] as u8, c[2] as u8, (a * 255.0) as u8]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_icon_has_the_right_size_and_transparent_corners() {
        let px = super::rgba(64);
        assert_eq!(px.len(), 64 * 64 * 4);
        assert_eq!(px[3], 0);
        let centre = (32 * 64 + 32) * 4;
        assert_eq!(px[centre + 3], 255);
    }
}
