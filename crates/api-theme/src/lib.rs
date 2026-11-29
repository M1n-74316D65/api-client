use api_core::types::{HttpMethod, ThemePreference};
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{App, Hsla, Window, WindowAppearance, px, rgb};

pub const MIN_ZOOM_FONT_PX: f32 = 11.0;
pub const DEFAULT_ZOOM_FONT_PX: f32 = 14.0;
pub const MAX_ZOOM_FONT_PX: f32 = 22.0;

fn hex(value: u32) -> Hsla {
    rgb(value).into()
}

/// Resolve a [`ThemePreference`] against a GPUI [`WindowAppearance`].
pub fn resolve_theme_mode(pref: ThemePreference, appearance: WindowAppearance) -> ThemeMode {
    if pref.is_dark(matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )) {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    }
}

/// Map an HTTP method to a semantic theme token color.
pub fn method_color(method: HttpMethod, theme: &Theme) -> Hsla {
    match method {
        HttpMethod::Get => theme.success,
        HttpMethod::Post => theme.info,
        HttpMethod::Put | HttpMethod::Patch => theme.warning,
        HttpMethod::Delete => theme.danger,
        HttpMethod::Head | HttpMethod::Options => theme.muted_foreground,
    }
}

/// Apply an application-wide `rem` base font size zoom (clamped to `11..=22 px`).
pub fn apply_zoom(font_size_px: f32, cx: &mut App) -> f32 {
    let clamped = font_size_px.clamp(MIN_ZOOM_FONT_PX, MAX_ZOOM_FONT_PX);
    Theme::update(cx, |theme| {
        theme.font_size = px(clamped);
    });
    clamped
}

/// Apply the product's cool-slate 3-tier surface hierarchy and locked cobalt accent
/// for the given [`ThemePreference`], resolving `System` against the current OS appearance.
pub fn apply_theme_preference(pref: ThemePreference, window: Option<&mut Window>, cx: &mut App) {
    let appearance = window
        .as_deref()
        .map(|w| w.appearance())
        .unwrap_or_else(|| cx.window_appearance());
    apply_app_theme(resolve_theme_mode(pref, appearance), window, cx);
}

/// Apply the product's cool-slate 3-tier surface hierarchy and locked cobalt accent
/// through GPUI Kit's global `Theme::update` path.
pub fn apply_app_theme(mode: ThemeMode, window: Option<&mut Window>, cx: &mut App) {
    Theme::change(mode, window, cx);

    Theme::update(cx, |theme| {
        theme.radius = px(6.);
        theme.radius_lg = px(8.);

        if theme.mode.is_dark() {
            let chrome = hex(0x0D1117);
            let canvas = hex(0x111827);
            let secondary = hex(0x0F1520);
            let muted = hex(0x1E293B);
            let border = hex(0x1F2937);
            let hover = hex(0x1B2434);
            let active_list = hex(0x1E3A5F);
            let fg = hex(0xF1F5F9);
            let muted_fg = hex(0x94A3B8);
            let accent = hex(0x3B82F6);
            let accent_hover = hex(0x2563EB);
            let accent_active = hex(0x1D4ED8);
            let accent_fg = hex(0xFFFFFF);

            theme.colors.background = canvas;
            theme.colors.foreground = fg;
            theme.colors.secondary = secondary;
            theme.colors.secondary_hover = hover;
            theme.colors.secondary_active = muted;
            theme.colors.secondary_foreground = fg;
            theme.colors.muted = muted;
            theme.colors.muted_foreground = muted_fg;
            theme.colors.border = border;
            theme.colors.input = border;
            theme.colors.accent = hover;
            theme.colors.accent_foreground = fg;

            theme.colors.primary = accent;
            theme.colors.primary_hover = accent_hover;
            theme.colors.primary_active = accent_active;
            theme.colors.primary_foreground = accent_fg;
            theme.colors.button_primary = accent;
            theme.colors.button_primary_hover = accent_hover;
            theme.colors.button_primary_active = accent_active;
            theme.colors.button_primary_foreground = accent_fg;
            theme.colors.ring = accent;
            theme.colors.caret = accent;

            theme.colors.title_bar = chrome;
            theme.colors.title_bar_border = border;
            theme.colors.status_bar = chrome;
            theme.colors.status_bar_border = border;

            theme.colors.sidebar = chrome;
            theme.colors.sidebar_border = border;
            theme.colors.sidebar_foreground = fg;
            theme.colors.sidebar_accent = hover;
            theme.colors.sidebar_accent_foreground = fg;
            theme.colors.sidebar_primary = accent;
            theme.colors.sidebar_primary_foreground = accent_fg;

            theme.colors.list = chrome;
            theme.colors.list_hover = hover;
            theme.colors.list_active = active_list;
            theme.colors.list_active_border = accent;
            theme.colors.list_head = secondary;
            theme.colors.accordion = chrome;

            theme.colors.tab_bar = secondary;
            theme.colors.tab_bar_segmented = muted;
            theme.colors.tab = chrome;
            theme.colors.tab_active = canvas;
            theme.colors.tab_foreground = muted_fg;
            theme.colors.tab_active_foreground = fg;
        } else {
            let chrome = hex(0xF3F5F8);
            let canvas = hex(0xFFFFFF);
            let secondary = hex(0xF8FAFC);
            let muted = hex(0xF1F5F9);
            let border = hex(0xE2E8F0);
            let hover = hex(0xE9EEF5);
            let active_list = hex(0xE0E7FF);
            let fg = hex(0x0F172A);
            let muted_fg = hex(0x64748B);
            let accent = hex(0x2563EB);
            let accent_hover = hex(0x1D4ED8);
            let accent_active = hex(0x1E40AF);
            let accent_fg = hex(0xFFFFFF);

            theme.colors.background = canvas;
            theme.colors.foreground = fg;
            theme.colors.secondary = secondary;
            theme.colors.secondary_hover = hover;
            theme.colors.secondary_active = muted;
            theme.colors.secondary_foreground = fg;
            theme.colors.muted = muted;
            theme.colors.muted_foreground = muted_fg;
            theme.colors.border = border;
            theme.colors.input = border;
            theme.colors.accent = hover;
            theme.colors.accent_foreground = fg;

            theme.colors.primary = accent;
            theme.colors.primary_hover = accent_hover;
            theme.colors.primary_active = accent_active;
            theme.colors.primary_foreground = accent_fg;
            theme.colors.button_primary = accent;
            theme.colors.button_primary_hover = accent_hover;
            theme.colors.button_primary_active = accent_active;
            theme.colors.button_primary_foreground = accent_fg;
            theme.colors.ring = accent;
            theme.colors.caret = accent;

            theme.colors.title_bar = chrome;
            theme.colors.title_bar_border = border;
            theme.colors.status_bar = chrome;
            theme.colors.status_bar_border = border;

            theme.colors.sidebar = chrome;
            theme.colors.sidebar_border = border;
            theme.colors.sidebar_foreground = fg;
            theme.colors.sidebar_accent = hover;
            theme.colors.sidebar_accent_foreground = fg;
            theme.colors.sidebar_primary = accent;
            theme.colors.sidebar_primary_foreground = accent_fg;

            theme.colors.list = chrome;
            theme.colors.list_hover = hover;
            theme.colors.list_active = active_list;
            theme.colors.list_active_border = accent;
            theme.colors.list_head = secondary;
            theme.colors.accordion = chrome;

            theme.colors.tab_bar = secondary;
            theme.colors.tab_bar_segmented = muted;
            theme.colors.tab = chrome;
            theme.colors.tab_active = canvas;
            theme.colors.tab_foreground = muted_fg;
            theme.colors.tab_active_foreground = fg;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_theme_mode_handles_system_and_explicit_modes() {
        assert_eq!(
            resolve_theme_mode(ThemePreference::System, WindowAppearance::Light),
            ThemeMode::Light
        );
        assert_eq!(
            resolve_theme_mode(ThemePreference::System, WindowAppearance::Dark),
            ThemeMode::Dark
        );
        assert_eq!(
            resolve_theme_mode(ThemePreference::System, WindowAppearance::VibrantDark),
            ThemeMode::Dark
        );
        assert_eq!(
            resolve_theme_mode(ThemePreference::Light, WindowAppearance::Dark),
            ThemeMode::Light
        );
        assert_eq!(
            resolve_theme_mode(ThemePreference::Dark, WindowAppearance::Light),
            ThemeMode::Dark
        );
    }
}
