use api_core::types::AuthKind;
use gpui_kit::component::form::{Field, Form};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::radio::RadioGroup;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::{Sizable as _, v_flex};
use gpui_kit::*;
use std::rc::Rc;

pub struct AuthInputs<'a> {
    pub kind: AuthKind,
    pub bearer: &'a Entity<InputState>,
    pub basic_user: &'a Entity<InputState>,
    pub basic_pass: &'a Entity<InputState>,
    pub apikey_header: &'a Entity<InputState>,
    pub apikey_value: &'a Entity<InputState>,
}

pub type AuthKindCallback = Rc<dyn Fn(AuthKind, &mut Window, &mut App)>;

pub fn render_auth_editor(
    inputs: AuthInputs<'_>,
    on_change_kind: AuthKindCallback,
    cx: &App,
) -> AnyElement {
    div()
        .id("auth-scroll")
        .size_full()
        .min_h_0()
        .overflow_y_scrollbar()
        .child(
            v_flex()
                .gap_4()
                .p_4()
                .child(
                    v_flex()
                        .gap_1p5()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(cx.theme().muted_foreground)
                                .child("Authentication type (supports {{VAR}} from active .env)"),
                        )
                        .child(
                            RadioGroup::horizontal("auth-kind")
                                .children(["None", "Bearer", "Basic", "API Key"])
                                .selected_index(Some(inputs.kind.index()))
                                .on_change(move |index, window, cx| {
                                    on_change_kind(AuthKind::from_index(*index), window, cx);
                                }),
                        ),
                )
                .child(match inputs.kind {
                    AuthKind::None => div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("No authentication header will be added automatically.")
                        .into_any_element(),
                    AuthKind::Bearer => Form::new()
                        .label_layout(Axis::Horizontal)
                        .child(
                            Field::new()
                                .label("Token")
                                .description("Sent as Authorization: Bearer <token>")
                                .child(
                                    Input::new(inputs.bearer)
                                        .id("auth-bearer-input")
                                        .mask_toggle()
                                        .small(),
                                ),
                        )
                        .into_any_element(),
                    AuthKind::Basic => Form::new()
                        .label_layout(Axis::Horizontal)
                        .child(
                            Field::new().label("Username").child(
                                Input::new(inputs.basic_user)
                                    .id("auth-basic-user")
                                    .small(),
                            ),
                        )
                        .child(
                            Field::new()
                                .label("Password")
                                .description("Encoded as Authorization: Basic <base64>")
                                .child(
                                    Input::new(inputs.basic_pass)
                                        .id("auth-basic-pass")
                                        .mask_toggle()
                                        .small(),
                                ),
                        )
                        .into_any_element(),
                    AuthKind::ApiKey => Form::new()
                        .label_layout(Axis::Horizontal)
                        .child(
                            Field::new().label("Header").child(
                                Input::new(inputs.apikey_header)
                                    .id("auth-apikey-header")
                                    .small(),
                            ),
                        )
                        .child(
                            Field::new().label("Value").child(
                                Input::new(inputs.apikey_value)
                                    .id("auth-apikey-value")
                                    .mask_toggle()
                                    .small(),
                            ),
                        )
                        .into_any_element(),
                }),
        )
        .into_any_element()
}
