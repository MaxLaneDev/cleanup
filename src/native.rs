use gpui::{Image, ImageFormat, Window, WindowAppearance, WindowBackgroundAppearance};
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, rc::Retained, runtime::AnyClass};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBitmapImageFileType, NSBitmapImageRep, NSGlassEffectView,
    NSGlassEffectViewStyle, NSImage, NSView, NSWindowOrderingMode, NSWorkspace,
};
use objc2_foundation::{
    NSDictionary, NSFileManager, NSPoint, NSRect, NSSize, NSString, NSUserDefaults,
    NSVolumeEnumerationOptions,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

pub const DATA: &str = "/System/Volumes/Data";

pub struct Volume {
    pub root: PathBuf,
    pub name: String,
}

pub fn volumes() -> Vec<Volume> {
    let manager = NSFileManager::defaultManager();
    // The startup volume's visible root is read-only. Scan its writable Data volume.
    let mut disks = vec![Volume {
        root: DATA.into(),
        name: manager
            .displayNameAtPath(&NSString::from_str("/"))
            .to_string(),
    }];
    if let Some(urls) = manager.mountedVolumeURLsIncludingResourceValuesForKeys_options(
        None,
        NSVolumeEnumerationOptions::SkipHiddenVolumes,
    ) {
        for url in urls.iter() {
            let Some(root) = url.to_file_path() else {
                continue;
            };
            if root.starts_with("/System/Volumes") || root == Path::new("/") {
                continue;
            }
            let name = root.file_name().unwrap().to_string_lossy().into_owned();
            disks.push(Volume { root, name });
        }
    }
    disks[1..].sort_by(|a, b| a.name.cmp(&b.name));
    disks
}

const DISPLAY: &str = "CleanupDisplayUUID";

pub fn preferred_display(cx: &gpui::App) -> Option<gpui::DisplayId> {
    let saved = NSUserDefaults::standardUserDefaults()
        .stringForKey(&NSString::from_str(DISPLAY))?
        .to_string();
    cx.displays()
        .into_iter()
        .find(|screen| screen.uuid().is_ok_and(|id| id.to_string() == saved))
        .map(|screen| screen.id())
}

pub fn track_display(window: &Window, cx: &gpui::App) {
    let save = |window: &Window, cx: &gpui::App| {
        if let Some(id) = window.display(cx).and_then(|screen| screen.uuid().ok()) {
            let value = NSString::from_str(&id.to_string());
            // SAFETY: NSString is a property-list value accepted by NSUserDefaults.
            unsafe {
                NSUserDefaults::standardUserDefaults()
                    .setObject_forKey(Some(&value), &NSString::from_str(DISPLAY));
            }
        }
    };
    // A disconnected display may come back. Don't replace its UUID on startup.
    if NSUserDefaults::standardUserDefaults()
        .stringForKey(&NSString::from_str(DISPLAY))
        .is_none()
    {
        save(window, cx);
    }
    window
        .observe_window_display(move |window, cx| save(window, cx))
        .detach();
}

const PARALLEL: &str = "CleanupParallelWork";

pub fn parallel() -> bool {
    NSUserDefaults::standardUserDefaults().boolForKey(&NSString::from_str(PARALLEL))
}

pub fn save_parallel(enabled: bool) {
    NSUserDefaults::standardUserDefaults().setBool_forKey(enabled, &NSString::from_str(PARALLEL));
}

const DELETE_DIRECTLY: &str = "CleanupDeleteDirectly";

pub fn removal() -> crate::cleanup::Removal {
    if NSUserDefaults::standardUserDefaults().boolForKey(&NSString::from_str(DELETE_DIRECTLY)) {
        crate::cleanup::Removal::Delete
    } else {
        crate::cleanup::Removal::Trash
    }
}

pub fn save_removal(removal: crate::cleanup::Removal) {
    NSUserDefaults::standardUserDefaults().setBool_forKey(
        removal == crate::cleanup::Removal::Delete,
        &NSString::from_str(DELETE_DIRECTLY),
    );
}

const THEME: &str = "CleanupAppearance";

pub fn theme() -> Option<WindowAppearance> {
    match NSUserDefaults::standardUserDefaults().integerForKey(&NSString::from_str(THEME)) {
        1 => Some(WindowAppearance::Light),
        2 => Some(WindowAppearance::Dark),
        _ => None,
    }
}

pub fn save_theme(theme: Option<WindowAppearance>) {
    let defaults = NSUserDefaults::standardUserDefaults();
    let key = NSString::from_str(THEME);
    match theme {
        Some(WindowAppearance::Light) => defaults.setInteger_forKey(1, &key),
        Some(WindowAppearance::Dark) => defaults.setInteger_forKey(2, &key),
        _ => defaults.removeObjectForKey(&key),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Glass,
    Blur,
    Solid,
}

impl gpui::Global for Effect {}

impl Effect {
    pub fn load() -> Self {
        match NSUserDefaults::standardUserDefaults()
            .integerForKey(&NSString::from_str("CleanupEffect"))
        {
            1 => Self::Blur,
            2 => Self::Solid,
            _ => Self::Glass,
        }
    }

    pub fn save(self) {
        NSUserDefaults::standardUserDefaults()
            .setInteger_forKey(self as isize, &NSString::from_str("CleanupEffect"));
    }

    pub fn tint(self, dark: bool) -> gpui::Rgba {
        let color = if dark { 0x17171900 } else { 0xf6f6f700 };
        let alpha = match self {
            Self::Solid => 255,
            Self::Glass => 133,
            Self::Blur => 169,
        };
        gpui::rgba(color | alpha)
    }
}

pub fn view(window: &Window) -> Option<Retained<NSView>> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return None;
    };
    // GPUI lends a live NSView on the main thread for the lifetime of the handle.
    unsafe { Retained::retain(handle.ns_view.cast::<NSView>().as_ptr()) }
}

#[derive(Default)]
pub struct Backdrop(Option<Retained<NSGlassEffectView>>);

impl Backdrop {
    pub fn apply(&mut self, effect: Effect, window: &Window) {
        if let Some(glass) = self.0.take() {
            glass.removeFromSuperview();
        }
        if effect == Effect::Solid {
            window.set_background_appearance(WindowBackgroundAppearance::Opaque);
        } else if effect == Effect::Glass
            && AnyClass::get(c"NSGlassEffectView").is_some()
            && let Some(view) = view(window)
            && let Some(content) = view.window().and_then(|w| w.contentView())
            && let Some(mtm) = MainThreadMarker::new()
        {
            let glass =
                NSGlassEffectView::initWithFrame(NSGlassEffectView::alloc(mtm), content.bounds());
            glass.setStyle(NSGlassEffectViewStyle::Clear);
            glass.setAutoresizingMask(
                NSAutoresizingMaskOptions::ViewWidthSizable
                    | NSAutoresizingMaskOptions::ViewHeightSizable,
            );
            window.set_background_appearance(WindowBackgroundAppearance::Transparent);
            content.addSubview_positioned_relativeTo(
                &glass,
                NSWindowOrderingMode::Below,
                Some(&view),
            );
            self.0 = Some(glass);
        } else {
            window.set_background_appearance(WindowBackgroundAppearance::Blurred);
        }
    }
}

pub fn app_icon(path: &Path) -> Option<Arc<Image>> {
    let icon = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(path.to_str()?));
    icon_png(&icon, 80.)
}

pub fn cleanup_icon(path: &Path) -> Option<Arc<Image>> {
    let icon =
        NSImage::initWithContentsOfFile(NSImage::alloc(), &NSString::from_str(path.to_str()?))?;
    icon_png(&icon, 160.)
}

fn icon_png(icon: &NSImage, pixels: f64) -> Option<Arc<Image>> {
    let mut rect = NSRect::new(NSPoint::new(0., 0.), NSSize::new(pixels, pixels));
    // AppKit selects the nearest representation. The rect stays live and there are no hints.
    let image = unsafe { icon.CGImageForProposedRect_context_hints(&mut rect, None, None) }?;
    let bitmap = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &image);
    // An empty dictionary requests the default PNG properties.
    let png = unsafe {
        bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }?;
    Some(Arc::new(Image::from_bytes(ImageFormat::Png, png.to_vec())))
}
