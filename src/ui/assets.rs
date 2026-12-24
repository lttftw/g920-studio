//! Embedded icon assets (Lucide, ISC; see assets/icons/LICENSE-LUCIDE.txt).

use gpui::{AssetSource, Result, SharedString};
use std::borrow::Cow;

macro_rules! icons {
    ($($name:literal),+ $(,)?) => {
        pub const ICON_NAMES: &[&str] = &[$($name),+];

        pub fn load_icon(path: &str) -> Option<&'static [u8]> {
            match path.strip_prefix("icons/").and_then(|p| p.strip_suffix(".svg")) {
                $(Some($name) => Some(include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icons/", $name, ".svg")) as &'static [u8]),)+
                _ => None,
            }
        }
    };
}

icons!(
    "arrow-left",
    "ban",
    "battery-charging",
    "bell",
    "camera",
    "check",
    "chevron-right",
    "circle-alert",
    "circle-check",
    "circle-stop",
    "circle-x",
    "copy",
    "cpu",
    "download",
    "eraser",
    "file-down",
    "file",
    "folder-open",
    "folder-plus",
    "folder",
    "hard-drive",
    "house",
    "info",
    "keyboard",
    "layers",
    "layout-dashboard",
    "link",
    "loader-circle",
    "lock",
    "memory-stick",
    "menu",
    "minus",
    "monitor-play",
    "monitor-smartphone",
    "mouse",
    "mouse-pointer-click",
    "package",
    "pencil",
    "play",
    "plus",
    "power",
    "refresh-cw",
    "rotate-ccw",
    "search",
    "settings",
    "sliders-horizontal",
    "smartphone",
    "sparkles",
    "sun",
    "moon",
    "square-terminal",
    "terminal",
    "trash",
    "triangle-alert",
    "unlock",
    "upload",
    "usb",
    "volume-1",
    "volume-2",
    "volume-x",
    "wifi-off",
    "wifi",
    "x",
    "zap",
);

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(load_icon(path).map(Cow::Borrowed))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        if path == "icons" || path == "icons/" {
            Ok(ICON_NAMES
                .iter()
                .map(|name| SharedString::from(format!("{name}.svg")))
                .collect())
        } else {
            Ok(Vec::new())
        }
    }
}
