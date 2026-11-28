use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::{DialogClose, DialogFooter};
use gpui_kit::component::form::{Field, Form};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::radio::RadioGroup;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Sizable as _, WindowExt as _};
use gpui_kit::*;

use super::ApiClientApp;
use crate::request::RequestOptions;
use crate::types::ThemePreference;

struct SettingsDialogView {
    app: Entity<ApiClientApp>,
    options: RequestOptions,
    theme_preference: ThemePreference,
    timeout_input: Entity<InputState>,
    _subscription: Subscription,
}

impl SettingsDialogView {
    fn new(
        app: Entity<ApiClientApp>,
        options: RequestOptions,
        theme_preference: ThemePreference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial_timeout = options.timeout_secs.to_string();
        let timeout_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("30")
                .default_value(initial_timeout)
        });

        let subscription = cx.subscribe(
            &timeout_input,
            move |this, state, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let raw = state.read(cx).value();
                    if let Ok(secs) = raw.trim().parse::<u64>() {
                        let clamped = secs.clamp(1, 300);
                        this.apply_options(cx, |opts| opts.timeout_secs = clamped);
                    }
                }
            },
        );

        Self {
            app,
            options,
            theme_preference,
            timeout_input,
            _subscription: subscription,
        }
    }

    fn apply_options(
        &mut self,
        cx: &mut Context<Self>,
        mutate: impl FnOnce(&mut RequestOptions) + Clone,
    ) {
        let mut next = self.options;
        mutate.clone()(&mut next);
        self.options = next;
        self.app.update(cx, |app, cx| {
            app.request_options = next;
            app.persist_config(cx);
            cx.notify();
        });
        cx.notify();
    }
}

impl Render for SettingsDialogView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let options = self.options;

        Form::new()
            .child(
                Field::new().label("Appearance").child(
                    RadioGroup::horizontal("settings-theme-mode")
                        .children(["System", "Light", "Dark"])
                        .selected_index(Some(self.theme_preference.index()))
                        .on_change(cx.listener(|this, index, window, cx| {
                            let pref = ThemePreference::from_index(*index);
                            this.theme_preference = pref;
                            this.app.update(cx, |app, cx| {
                                app.set_theme_preference(pref, window, cx);
                            });
                            cx.notify();
                        })),
                ),
            )
            .child(
                Field::new()
                    .label("Timeout (seconds)")
                    .description("Applied per request (1 to 300 seconds).")
                    .child(
                        Input::new(&self.timeout_input)
                            .id("settings-timeout-input")
                            .accessibility_id("settings-timeout-input")
                            .aria_label("Request timeout seconds")
                            .small(),
                    ),
            )
            .child(
                Field::new().label_indent(false).child(
                    Switch::new("settings-follow-redirects")
                        .label("Follow HTTP redirects")
                        .checked(options.follow_redirects)
                        .on_change(cx.listener(|this, checked, _, cx| {
                            let val = *checked;
                            this.apply_options(cx, |opts| opts.follow_redirects = val);
                        })),
                ),
            )
            .child(
                Field::new().label_indent(false).child(
                    Switch::new("settings-insecure-tls")
                        .label("Allow invalid TLS certificates (localhost dev)")
                        .checked(options.allow_insecure_tls)
                        .on_change(cx.listener(|this, checked, _, cx| {
                            let val = *checked;
                            this.apply_options(cx, |opts| opts.allow_insecure_tls = val);
                        })),
                ),
            )
    }
}

impl ApiClientApp {
    pub(super) fn open_settings_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let app_entity = cx.entity();
        let initial_options = self.request_options;
        let initial_theme = self.theme_preference;
        let view = cx.new(|cx| {
            SettingsDialogView::new(app_entity, initial_options, initial_theme, window, cx)
        });

        window.open_dialog(cx, move |dialog, _, _| {
            dialog
                .title("Settings")
                .child(view.clone())
                .footer(DialogFooter::new().child(
                    DialogClose::new().child(Button::new("settings-done").primary().label("Done")),
                ))
        });
    }
}
