use api_core::storage::AppConfig;
use api_core::types::{SplitLayout, ThemePreference};
use api_theme::{DEFAULT_ZOOM_FONT_PX, MAX_ZOOM_FONT_PX, MIN_ZOOM_FONT_PX};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::setting::{
    NumberFieldOptions, SettingField, SettingGroup, SettingItem, SettingPage, Settings,
};
use gpui_kit::{App, AppContext as _, Entity, ParentElement as _, SharedString, Window, rems};
use std::rc::Rc;

/// Snapshot of user-editable application preferences managed by the Settings sheet.
#[derive(Clone, Debug, PartialEq)]
pub struct SettingsModel {
    pub theme_preference: ThemePreference,
    pub font_size_px: f32,
    pub split_layout: SplitLayout,
    pub request_timeout_secs: u64,
    pub follow_redirects: bool,
    pub allow_insecure_tls: bool,
    pub use_cookies: bool,
    pub proxy_url: String,
    pub soft_wrap: bool,
}

impl Default for SettingsModel {
    fn default() -> Self {
        Self::from_config(&AppConfig::default())
    }
}

impl SettingsModel {
    pub fn from_config(config: &AppConfig) -> Self {
        let theme_preference = match config.theme_mode.as_deref() {
            Some("light") => ThemePreference::Light,
            Some("dark") => ThemePreference::Dark,
            _ => ThemePreference::System,
        };
        let split_layout = match config.split_layout.as_deref() {
            Some("vertical") => SplitLayout::Vertical,
            _ => SplitLayout::Horizontal,
        };

        Self {
            theme_preference,
            font_size_px: config
                .font_size_px
                .unwrap_or(DEFAULT_ZOOM_FONT_PX)
                .clamp(MIN_ZOOM_FONT_PX, MAX_ZOOM_FONT_PX),
            split_layout,
            request_timeout_secs: config.timeout_secs.unwrap_or(30).clamp(1, 300),
            follow_redirects: config.follow_redirects.unwrap_or(true),
            allow_insecure_tls: config.allow_insecure_tls.unwrap_or(false),
            use_cookies: config.use_cookies.unwrap_or(true),
            proxy_url: config.proxy_url.clone().unwrap_or_default(),
            soft_wrap: config.soft_wrap.unwrap_or(true),
        }
    }

    pub fn apply_to_config(&self, config: &mut AppConfig) {
        config.theme_mode = Some(theme_to_key(self.theme_preference).to_string());
        config.font_size_px = Some(self.font_size_px.clamp(MIN_ZOOM_FONT_PX, MAX_ZOOM_FONT_PX));
        config.split_layout = Some(layout_to_key(self.split_layout).to_string());
        config.timeout_secs = Some(self.request_timeout_secs.clamp(1, 300));
        config.follow_redirects = Some(self.follow_redirects);
        config.allow_insecure_tls = Some(self.allow_insecure_tls);
        config.use_cookies = Some(self.use_cookies);
        let trimmed_proxy = self.proxy_url.trim().to_string();
        config.proxy_url = if trimmed_proxy.is_empty() {
            None
        } else {
            Some(trimmed_proxy)
        };
        config.soft_wrap = Some(self.soft_wrap);
    }
}

type SettingsChangedCallback = Rc<dyn Fn(SettingsModel, &mut App)>;

fn theme_to_key(pref: ThemePreference) -> SharedString {
    match pref {
        ThemePreference::System => "system".into(),
        ThemePreference::Light => "light".into(),
        ThemePreference::Dark => "dark".into(),
    }
}

fn key_to_theme(key: &str) -> ThemePreference {
    match key {
        "light" => ThemePreference::Light,
        "dark" => ThemePreference::Dark,
        _ => ThemePreference::System,
    }
}

fn layout_to_key(layout: SplitLayout) -> SharedString {
    match layout {
        SplitLayout::Horizontal => "horizontal".into(),
        SplitLayout::Vertical => "vertical".into(),
    }
}

fn key_to_layout(key: &str) -> SplitLayout {
    match key {
        "vertical" => SplitLayout::Vertical,
        _ => SplitLayout::Horizontal,
    }
}

fn update_and_emit(
    model: &Entity<SettingsModel>,
    cb: &SettingsChangedCallback,
    cx: &mut App,
    mutate: impl FnOnce(&mut SettingsModel),
) {
    let snapshot = model.update(cx, |m, cx| {
        mutate(m);
        cx.notify();
        m.clone()
    });
    cb(snapshot, cx);
}

/// Open the non-modal right Settings sheet structured with GPUI Kit's `Settings` component.
pub fn open_settings_sheet(
    initial: SettingsModel,
    on_change: impl Fn(SettingsModel, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let state = cx.new(|_| initial);
    let cb: SettingsChangedCallback = Rc::new(on_change);

    window.open_sheet(cx, move |sheet, _, _| {
        let model = state.clone();
        let cb_theme = cb.clone();
        let cb_zoom = cb.clone();
        let cb_split = cb.clone();
        let cb_timeout = cb.clone();
        let cb_redirect = cb.clone();
        let cb_tls = cb.clone();
        let cb_cookie = cb.clone();
        let cb_proxy = cb.clone();
        let cb_wrap = cb.clone();

        let m_theme_r = model.clone();
        let m_theme_w = model.clone();
        let m_zoom_r = model.clone();
        let m_zoom_w = model.clone();
        let m_split_r = model.clone();
        let m_split_w = model.clone();
        let m_timeout_r = model.clone();
        let m_timeout_w = model.clone();
        let m_redirect_r = model.clone();
        let m_redirect_w = model.clone();
        let m_tls_r = model.clone();
        let m_tls_w = model.clone();
        let m_cookie_r = model.clone();
        let m_cookie_w = model.clone();
        let m_proxy_r = model.clone();
        let m_proxy_w = model.clone();
        let m_wrap_r = model.clone();
        let m_wrap_w = model.clone();

        let settings = Settings::new("api-client-settings")
            .page(
                SettingPage::new("General").default_open(true).group(
                    SettingGroup::new()
                        .title("Appearance & Layout")
                        .item(
                            SettingItem::new(
                                "Theme",
                                SettingField::dropdown(
                                    vec![
                                        ("system".into(), "System".into()),
                                        ("light".into(), "Light".into()),
                                        ("dark".into(), "Dark".into()),
                                    ],
                                    move |cx| theme_to_key(m_theme_r.read(cx).theme_preference),
                                    move |val, cx| {
                                        update_and_emit(&m_theme_w, &cb_theme, cx, |m| {
                                            m.theme_preference = key_to_theme(val.as_ref());
                                        });
                                    },
                                )
                                .default_value("system"),
                            )
                            .description("Follow OS appearance or force Light / Dark theme."),
                        )
                        .item(
                            SettingItem::new(
                                "UI Zoom (px)",
                                SettingField::number_input(
                                    NumberFieldOptions {
                                        min: f64::from(MIN_ZOOM_FONT_PX),
                                        max: f64::from(MAX_ZOOM_FONT_PX),
                                        step: 1.0,
                                    },
                                    move |cx| f64::from(m_zoom_r.read(cx).font_size_px),
                                    move |val, cx| {
                                        update_and_emit(&m_zoom_w, &cb_zoom, cx, |m| {
                                            m.font_size_px = (val as f32)
                                                .clamp(MIN_ZOOM_FONT_PX, MAX_ZOOM_FONT_PX);
                                        });
                                    },
                                )
                                .default_value(f64::from(DEFAULT_ZOOM_FONT_PX)),
                            )
                            .description("Base rem font size between 11 px and 22 px."),
                        )
                        .item(
                            SettingItem::new(
                                "Split Layout",
                                SettingField::dropdown(
                                    vec![
                                        ("horizontal".into(), "Side by Side".into()),
                                        ("vertical".into(), "Top / Bottom".into()),
                                    ],
                                    move |cx| layout_to_key(m_split_r.read(cx).split_layout),
                                    move |val, cx| {
                                        update_and_emit(&m_split_w, &cb_split, cx, |m| {
                                            m.split_layout = key_to_layout(val.as_ref());
                                        });
                                    },
                                )
                                .default_value("horizontal"),
                            )
                            .description("Arrange request builder and response inspector."),
                        ),
                ),
            )
            .page(
                SettingPage::new("HTTP Client").group(
                    SettingGroup::new()
                        .title("Transport & Security")
                        .item(
                            SettingItem::new(
                                "Timeout (seconds)",
                                SettingField::number_input(
                                    NumberFieldOptions {
                                        min: 1.0,
                                        max: 300.0,
                                        step: 5.0,
                                    },
                                    move |cx| m_timeout_r.read(cx).request_timeout_secs as f64,
                                    move |val, cx| {
                                        update_and_emit(&m_timeout_w, &cb_timeout, cx, |m| {
                                            m.request_timeout_secs =
                                                (val.round() as u64).clamp(1, 300);
                                        });
                                    },
                                )
                                .default_value(30.0),
                            )
                            .description("Maximum time to wait for an HTTP response."),
                        )
                        .item(
                            SettingItem::new(
                                "Follow Redirects",
                                SettingField::switch(
                                    move |cx| m_redirect_r.read(cx).follow_redirects,
                                    move |val, cx| {
                                        update_and_emit(&m_redirect_w, &cb_redirect, cx, |m| {
                                            m.follow_redirects = val;
                                        });
                                    },
                                )
                                .default_value(true),
                            )
                            .description("Automatically follow HTTP 3xx redirects."),
                        )
                        .item(
                            SettingItem::new(
                                "Allow Insecure TLS",
                                SettingField::switch(
                                    move |cx| m_tls_r.read(cx).allow_insecure_tls,
                                    move |val, cx| {
                                        update_and_emit(&m_tls_w, &cb_tls, cx, |m| {
                                            m.allow_insecure_tls = val;
                                        });
                                    },
                                )
                                .default_value(false),
                            )
                            .description("Accept self-signed or untrusted TLS certificates."),
                        )
                        .item(
                            SettingItem::new(
                                "Enable Cookie Jar",
                                SettingField::switch(
                                    move |cx| m_cookie_r.read(cx).use_cookies,
                                    move |val, cx| {
                                        update_and_emit(&m_cookie_w, &cb_cookie, cx, |m| {
                                            m.use_cookies = val;
                                        });
                                    },
                                )
                                .default_value(true),
                            )
                            .description("Store and send cookies across requests."),
                        )
                        .item(
                            SettingItem::new(
                                "HTTP Proxy URL",
                                SettingField::input(
                                    move |cx| m_proxy_r.read(cx).proxy_url.clone().into(),
                                    move |val, cx| {
                                        update_and_emit(&m_proxy_w, &cb_proxy, cx, |m| {
                                            m.proxy_url = val.to_string();
                                        });
                                    },
                                ),
                            )
                            .description("Optional proxy, e.g. http://127.0.0.1:8080."),
                        ),
                ),
            )
            .page(
                SettingPage::new("Editor").group(
                    SettingGroup::new().title("Code & Response View").item(
                        SettingItem::new(
                            "Soft Wrap",
                            SettingField::switch(
                                move |cx| m_wrap_r.read(cx).soft_wrap,
                                move |val, cx| {
                                    update_and_emit(&m_wrap_w, &cb_wrap, cx, |m| {
                                        m.soft_wrap = val;
                                    });
                                },
                            )
                            .default_value(true),
                        )
                        .description("Wrap long lines in body and response editors."),
                    ),
                ),
            );

        sheet.size(rems(46.0)).title("Settings").child(settings)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        Bounds, InteractiveElement as _, Render, Styled as _, TestAppContext, WindowBounds,
        WindowOptions, div, px, size,
    };
    use std::cell::RefCell;

    struct SettingsHost;
    impl Render for SettingsHost {
        fn render(
            &mut self,
            _: &mut Window,
            _: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            div().id("settings-host").size_full()
        }
    }

    #[gpui_kit::test]
    fn settings_sheet_opens_and_syncs_model(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let latest: Rc<RefCell<Option<SettingsModel>>> = Rc::new(RefCell::new(None));
        let latest_ref = latest.clone();

        let (handle, _) = cx
            .update(|cx| {
                gpui_kit::open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                            Default::default(),
                            size(px(900.), px(640.)),
                        ))),
                        ..Default::default()
                    },
                    cx,
                    |_, cx| cx.new(|_| SettingsHost),
                )
            })
            .expect("open window");

        cx.update_window(handle, |_, window, cx| {
            open_settings_sheet(
                SettingsModel::default(),
                move |m, _| {
                    *latest_ref.borrow_mut() = Some(m);
                },
                window,
                cx,
            );
            window.render_frame(cx);
            assert!(window.has_active_sheet(cx));
        })
        .unwrap();

        let mut cfg = AppConfig::default();
        let mut model = SettingsModel::from_config(&cfg);
        model.theme_preference = ThemePreference::Dark;
        model.font_size_px = 18.0;
        model.allow_insecure_tls = true;
        model.apply_to_config(&mut cfg);
        assert_eq!(cfg.theme_mode.as_deref(), Some("dark"));
        assert_eq!(cfg.font_size_px, Some(18.0));
        assert_eq!(cfg.allow_insecure_tls, Some(true));
    }
}
