//! The Tabula window.

mod ai_panel;
mod connect;
mod data;
mod erd;
mod grid;
mod history;
mod query;
mod sql_complete;
mod structure;
mod workspace;

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::component::{Icon, Theme, ThemeMode};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    App, AppContext as _, Bounds, HeadlessAppContext, Hsla, KeyBinding, Pixels, Rems,
    SharedString, TitlebarOptions, WindowBounds, WindowOptions, point, px, rems, rgb, size,
};

use crate::settings;

pub use workspace::Workspace;

gpui_kit::actions!(
    tabula,
    [
        RunQuery,
        NewQuery,
        CloseTab,
        ToggleAi,
        AskAiInEditor,
        Refresh,
        NextPage,
        PrevPage,
        CopySelection,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        ToggleHistory,
        SaveChanges,
        EditCell,
        Dismiss,
    ]
);

/// A Lucide icon by name, e.g. `icon("database")`.
pub fn icon(name: &str) -> Icon {
    Icon::empty().path(SharedString::from(format!("icons/{name}.svg")))
}

/// A shortcut as this platform writes it: `shortcut("enter")` is
/// "Ctrl+Enter" on Linux and Windows and "⌘⏎" on macOS. `keys` is what
/// follows the platform modifier, in key-binding syntax ("shift-a", "=").
pub fn shortcut(keys: &'static str) -> String {
    let Ok(mut k) = gpui_kit::Keystroke::parse(keys) else {
        return keys.to_string();
    };
    if cfg!(target_os = "macos") {
        k.modifiers.platform = true;
    } else {
        k.modifiers.control = true;
    }
    gpui_kit::component::kbd::Kbd::format(&k)
}

/// `n` with thousands separators: 100000 is "100,000".
pub fn thousands(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if n < 0 {
        out.push('-');
    }
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// An error from the database, shown in place of what failed to load: one
/// look for it everywhere, monospaced so SQL in it lines up, wrapping so a
/// long message stays readable.
pub fn error_panel(text: impl Into<SharedString>, cx: &App) -> gpui_kit::Div {
    use gpui_kit::component::ActiveTheme as _;
    use gpui_kit::{ParentElement as _, Styled as _};
    let theme = cx.theme();
    gpui_kit::div()
        .p_3()
        .rounded(theme.radius)
        .border_1()
        .border_color(theme.danger.opacity(0.5))
        .bg(theme.danger.opacity(0.08))
        .text_color(theme.danger)
        .font_family(theme.mono_font_family.clone())
        .text_size(rem(12.))
        .whitespace_normal()
        .child(text.into())
}

pub fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

/// The app icon (rendered from `assets/icon.svg` by build.rs).
pub fn logo() -> Arc<gpui_kit::Image> {
    static LOGO: std::sync::OnceLock<Arc<gpui_kit::Image>> = std::sync::OnceLock::new();
    LOGO.get_or_init(|| {
        Arc::new(gpui_kit::Image::from_bytes(
            gpui_kit::ImageFormat::Png,
            include_bytes!(concat!(env!("OUT_DIR"), "/icon.png")).to_vec(),
        ))
    })
    .clone()
}

/// A length that follows the text size: `v` is its pixel size at 13px text.
pub fn rem(v: f32) -> Rems {
    rems(v / 13.)
}

/// Like [`rem`], for the places that need pixels.
pub fn scale(cx: &App, v: f32) -> Pixels {
    use gpui_kit::component::ActiveTheme as _;
    px(v * cx.theme().font_size.as_f32() / 13.)
}

/// Switch between the dark and light themes, keeping Tabula's accent colour
/// and text size.
pub fn set_theme(cx: &mut App, dark: bool, font_size: f32) {
    Theme::change(if dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
    Theme::update(cx, |t| {
        t.font_size = px(font_size);
        t.mono_font_size = px(font_size - 1.);
        t.radius = px(6.);
        // A database-blue accent.
        let (primary, hover) = if dark { (0x3b82f6, 0x60a5fa) } else { (0x2563eb, 0x1d4ed8) };
        t.primary = c(primary);
        t.primary_hover = c(hover);
        t.primary_active = c(hover);
        t.button_primary = c(primary);
        t.button_primary_hover = c(hover);
        t.button_primary_active = c(hover);
        t.ring = c(primary);
        t.caret = c(primary);
        t.link = c(primary);
    });
    cx.refresh_windows();
}

/// Where to open the window: where it was last time, if that is still on a
/// screen, else centred.
fn window_bounds(saved: Option<settings::WindowPlace>, cx: &App) -> WindowBounds {
    let centred = WindowBounds::Windowed(Bounds::centered(None, size(px(1400.), px(880.)), cx));
    let Some(w) = saved.filter(|w| w.width >= 400. && w.height >= 300.) else {
        return centred;
    };
    // The title bar must land on a screen that is still connected.
    let (grab_x, grab_y) = (w.x + w.width.min(200.), w.y + 10.);
    let on_screen = cx.displays().iter().any(|d| {
        let b = d.bounds();
        let (x0, y0) = (b.origin.x.as_f32(), b.origin.y.as_f32());
        grab_x >= x0 && grab_x <= x0 + b.size.width.as_f32() && grab_y >= y0 && grab_y <= y0 + b.size.height.as_f32()
    });
    if !on_screen {
        return centred;
    }
    let bounds = Bounds { origin: point(px(w.x), px(w.y)), size: size(px(w.width), px(w.height)) };
    if w.maximized { WindowBounds::Maximized(bounds) } else { WindowBounds::Windowed(bounds) }
}

/// Set the UI text size; rem-based sizes and the SQL editor follow it.
pub fn set_font_size(cx: &mut App, size: f32) {
    Theme::update(cx, |t| {
        t.font_size = px(size);
        t.mono_font_size = px(size - 1.);
    });
    cx.refresh_windows();
}

/// A key with Ctrl on Linux and Windows, Cmd on macOS.
macro_rules! key {
    ($k:literal) => {
        if cfg!(target_os = "macos") {
            concat!("cmd-", $k)
        } else {
            concat!("ctrl-", $k)
        }
    };
}

/// Theme and key bindings: everything both the window and headless
/// screenshots need.
fn setup(cx: &mut App, dark: bool, font_size: f32) {
    gpui_kit::init(cx);
    set_theme(cx, dark, font_size);
    bind_keys(cx);
}

fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(key!("enter"), RunQuery, Some("QueryTab")),
        KeyBinding::new("f5", RunQuery, Some("QueryTab")),
        KeyBinding::new(key!("k"), AskAiInEditor, Some("QueryTab")),
        KeyBinding::new(key!("t"), NewQuery, Some("Workspace")),
        KeyBinding::new(key!("w"), CloseTab, Some("Workspace")),
        KeyBinding::new(key!("shift-a"), ToggleAi, Some("Workspace")),
        KeyBinding::new(key!("r"), Refresh, Some("Workspace")),
        KeyBinding::new(key!("c"), CopySelection, Some("ResultGrid")),
        KeyBinding::new(key!("h"), ToggleHistory, Some("Workspace")),
        KeyBinding::new(key!("="), ZoomIn, Some("Workspace")),
        KeyBinding::new(key!("+"), ZoomIn, Some("Workspace")),
        KeyBinding::new(key!("-"), ZoomOut, Some("Workspace")),
        KeyBinding::new(key!("0"), ZoomReset, Some("Workspace")),
        KeyBinding::new(key!("s"), SaveChanges, Some("DataTab")),
        KeyBinding::new("f2", EditCell, Some("DataTab")),
        // Closes the topmost dialog or viewer. Text fields hand Escape on
        // when they have nothing of their own to dismiss.
        KeyBinding::new("escape", Dismiss, Some("Workspace")),
    ]);
}

pub fn run(url: Option<String>, connect: Option<String>) -> anyhow::Result<()> {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx: &mut App| {
            let saved = settings::load();
            let dark = saved.dark().unwrap_or(!matches!(
                cx.window_appearance(),
                gpui_kit::WindowAppearance::Light | gpui_kit::WindowAppearance::VibrantLight
            ));
            setup(cx, dark, saved.font_size());
            let bounds = window_bounds(saved.window, cx);
            let opened = gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(bounds),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Tabula".into()),
                        ..Default::default()
                    }),
                    window_min_size: Some(size(px(800.), px(500.))),
                    app_id: Some("tabula".into()),
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| Workspace::new(url.clone(), connect.clone(), true, window, cx)),
            );
            if let Err(e) = opened {
                eprintln!("couldn't open the window: {e}");
                cx.quit();
            }
            cx.on_window_closed(|cx, _| cx.quit()).detach();
            cx.activate(true);
        });
    Ok(())
}

/// Render the main views headless (no display needed) to PNGs, dark and
/// light. With `url`, connect first so the views show real data.
pub fn screenshots(dir: PathBuf, url: Option<String>, connect: Option<String>) -> anyhow::Result<()> {
    std::fs::create_dir_all(&dir)?;
    for dark in [true, false] {
        let mut cx = HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::AllAssets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(|cx| setup(cx, dark, settings::DEFAULT_FONT_SIZE));
        let (win, ws) = cx.update(|cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: point(px(0.), px(0.)),
                        size: size(px(1400.), px(880.)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| Workspace::new(url.clone(), connect.clone(), false, window, cx)),
            )
        })?;
        let mode = if dark { "dark" } else { "light" };
        let settle = |cx: &mut HeadlessAppContext| -> anyhow::Result<()> {
            // Database work runs on tokio; give it time to come back.
            for _ in 0..40 {
                std::thread::sleep(std::time::Duration::from_millis(50));
                cx.run_until_parked();
                cx.update_window(win, |_, window, cx| window.render_frame(cx))?;
            }
            Ok(())
        };
        let shoot = |cx: &mut HeadlessAppContext, name: &str| -> anyhow::Result<()> {
            let p = dir.join(format!("{name}-{mode}.png"));
            cx.capture_screenshot(win)?.save(&p)?;
            println!("saved {}", p.display());
            Ok(())
        };
        settle(&mut cx)?;
        shoot(&mut cx, "start")?;
        if url.is_none() && connect.is_none() {
            continue;
        }
        for step in workspace::ShotStep::ALL {
            cx.update_window(win, |_, window, cx| {
                ws.update(cx, |w, cx| w.shot(step, window, cx))
            })?;
            settle(&mut cx)?;
            if !matches!(step, workspace::ShotStep::EditOpen) {
                shoot(&mut cx, step.name())?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{shortcut, thousands};

    #[test]
    fn counts_get_thousands_separators() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1000), "1,000");
        assert_eq!(thousands(100000), "100,000");
        assert_eq!(thousands(-1234567), "-1,234,567");
    }

    #[test]
    fn shortcuts_are_written_the_platform_way() {
        if cfg!(target_os = "macos") {
            assert_eq!(shortcut("enter"), "⌘⏎");
            assert_eq!(shortcut("shift-a"), "⇧⌘A");
        } else {
            assert_eq!(shortcut("enter"), "Ctrl+Enter");
            assert_eq!(shortcut("shift-a"), "Ctrl+Shift+A");
            assert_eq!(shortcut("="), "Ctrl+=");
        }
    }
}
