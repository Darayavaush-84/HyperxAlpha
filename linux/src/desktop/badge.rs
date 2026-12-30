//! Compact status icon drawn directly into a 64 by 64 RGBA buffer.
use hyperx_alpha::Headset;
use tauri::image::Image;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Badge {
    battery: u8,
    charging: bool,
    pub(super) muted: bool,
}

impl Badge {
    pub fn from_headset(h: &Headset) -> Option<Self> {
        Some(Self {
            battery: h.battery?,
            charging: h.charging == Some(true),
            muted: h.muted == Some(true),
        })
    }

    pub fn image(self) -> Image<'static> {
        let white = [237, 244, 255, 255];
        let ink = [20, 29, 42, 255];
        let accent = if self.charging {
            [81, 216, 178, 255]
        } else if self.battery <= 20 {
            [255, 169, 93, 255]
        } else {
            [98, 198, 255, 255]
        };
        let height = (30 * i32::from(self.battery) + 50) / 100;
        let mut pixels = vec![0; 64 * 64 * 4];
        for y in 0i32..64 {
            for x in 0i32..64 {
                let dx = (x - 32).abs();
                let radius = dx * dx + (y - 32).pow(2);
                let mut color = [0; 4];
                if y <= 32 && (22 * 22..=31 * 31).contains(&radius)
                    || (21..=31).contains(&dx) && (30..=53).contains(&y)
                {
                    color = ink;
                }
                if y <= 32 && (24 * 24..=29 * 29).contains(&radius)
                    || (23..=29).contains(&dx) && (31..=51).contains(&y)
                {
                    color = white;
                }
                if dx <= 16 && (19..=60).contains(&y) || dx <= 7 && (15..=19).contains(&y) {
                    color = ink;
                }
                if dx <= 14 && (21..=58).contains(&y) || dx <= 5 && (17..=21).contains(&y) {
                    color = white;
                }
                if dx <= 10 && (25..=54).contains(&y) {
                    color = if y >= 55 - height { accent } else { ink };
                }
                if self.charging
                    && ((y + x >= 64 && y + x <= 72 && y <= 41 && x <= 36)
                        || (y + x >= 72 && y + x <= 80 && y >= 38 && x >= 28))
                    && (25..=54).contains(&y)
                {
                    color = if y >= 55 - height { ink } else { white };
                }
                if self.muted {
                    let distance = (x - 52).pow(2) + (y - 48).pow(2);
                    if distance <= 12 * 12 {
                        color = ink;
                    }
                    if distance <= 10 * 10 {
                        color = [240, 51, 75, 255];
                    }
                    if (46..=58).contains(&x) && (47..=49).contains(&y) {
                        color = white;
                    }
                }
                let index = ((y * 64 + x) * 4) as usize;
                pixels[index..index + 4].copy_from_slice(&color);
            }
        }
        Image::new_owned(pixels, 64, 64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn battery_charge_and_mute_change_the_icon() {
        let mut h = Headset::default();
        assert_eq!(Badge::from_headset(&h), None);
        h.battery = Some(75);
        let normal = Badge::from_headset(&h).unwrap().image();
        assert_eq!(normal.rgba().len(), 64 * 64 * 4);
        h.charging = Some(true);
        let charging = Badge::from_headset(&h).unwrap().image();
        assert_ne!(normal.rgba(), charging.rgba());
        h.muted = Some(true);
        assert_ne!(
            charging.rgba(),
            Badge::from_headset(&h).unwrap().image().rgba()
        );
    }
}
