use std::{fs, path::Path};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub fn from_points((ax, ay): (i32, i32), (bx, by): (i32, i32)) -> Self {
        Self {
            x: ax.min(bx),
            y: ay.min(by),
            width: (ax - bx).abs(),
            height: (ay - by).abs(),
        }
    }

    pub fn right(self) -> i32 {
        self.x + self.width
    }

    pub fn bottom(self) -> i32 {
        self.y + self.height
    }

    pub fn contains(self, (x, y): (i32, i32)) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    pub fn intersection(self, other: Self) -> Option<Self> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let width = self.right().min(other.right()) - x;
        let height = self.bottom().min(other.bottom()) - y;
        (width > 0 && height > 0).then_some(Self {
            x,
            y,
            width,
            height,
        })
    }

    pub fn clamp(self, (x, y): (i32, i32)) -> (i32, i32) {
        (
            x.clamp(self.x, self.right()),
            y.clamp(self.y, self.bottom()),
        )
    }

    pub fn capture_size(self) -> Option<Self> {
        (self.width >= 8 && self.height >= 8).then_some(Self {
            width: self.width & !1,
            height: self.height & !1,
            ..self
        })
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub hotkey: String,
    pub discard_hotkey: String,
    pub max_duration_secs: u64,
    pub min_free_disk_mb: u64,
    pub fps: u32,
    pub max_width: u32,
    pub colors: u32,
    pub dither: String,
    pub draw_mouse: bool,
    pub keep_for_days: u64,
    pub clipboard_mime_type: String,
    pub auto_update: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hotkey: "CommandOrControl+Shift+G".to_owned(),
            discard_hotkey: "Escape".to_owned(),
            max_duration_secs: 300,
            min_free_disk_mb: 500,
            fps: 12,
            max_width: 800,
            colors: 128,
            dither: "none".to_owned(),
            draw_mouse: true,
            keep_for_days: 7,
            clipboard_mime_type: "text/uri-list".to_owned(),
            auto_update: true,
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let contents = match fs::read_to_string(path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => return Err(error.into()),
        };
        let settings: Self = serde_json::from_str(&contents)?;
        anyhow::ensure!((1..=1000).contains(&settings.fps), "fps must be 1–1000");
        anyhow::ensure!((4..=256).contains(&settings.colors), "colors must be 4–256");
        anyhow::ensure!(
            !settings.dither.is_empty()
                && settings
                    .dither
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "_:=".contains(c)),
            "dither must name an FFmpeg palette dither mode"
        );
        Ok(settings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_keeps_negative_screen_origin_and_even_size() {
        let rect = Rect::from_points((-31, 48), (-120, 25))
            .capture_size()
            .unwrap();
        assert_eq!(
            rect,
            Rect {
                x: -120,
                y: 25,
                width: 88,
                height: 22
            }
        );
    }

    #[test]
    fn drag_clamps_to_origin_monitor_and_rejects_stray_click() {
        let monitor = Rect::from_points((-1920, -50), (0, 1030));
        assert_eq!(monitor.clamp((40, -85)), (0, -50));
        assert!(
            Rect::from_points((-2, 0), (0, 120))
                .capture_size()
                .is_none()
        );
    }

    #[test]
    fn legacy_partial_settings_keep_other_defaults() {
        let settings: Settings =
            serde_json::from_str(r#"{"maxWidth":0,"drawMouse":false}"#).unwrap();
        assert_eq!(settings.max_width, 0);
        assert!(!settings.draw_mouse);
        assert_eq!(settings.fps, 12);
    }
}
