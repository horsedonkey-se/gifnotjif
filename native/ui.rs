use std::sync::mpsc::Sender;

use gpui::{
    Bounds, Context, Div, FocusHandle, Hsla, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Render, StatefulInteractiveElement, Styled, Window, WindowAppearance,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div, point, px, rgb, rgba,
    size,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::HWND;

use crate::{Rect, windows::Monitor};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Region,
    Window,
}

pub enum Action {
    Mode(Mode),
    SwitchMode,
    Pick(usize, (i32, i32)),
    Release((i32, i32)),
    CancelSelection,
    Stop,
    Discard,
}

struct Theme {
    surface: Hsla,
    text: Hsla,
    muted: Hsla,
    border: Hsla,
    track: Hsla,
    hover: Hsla,
    primary: Hsla,
    on_primary: Hsla,
    red: Hsla,
    amber: Hsla,
}

impl Theme {
    fn for_window(window: &Window) -> Self {
        let dark = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let [
            surface,
            text,
            muted,
            border,
            track,
            hover,
            primary,
            on_primary,
            red,
            amber,
        ] = if dark {
            [
                0x1b1b1b, 0xf5f5f5, 0xa3a3a3, 0x383838, 0x252525, 0x404040, 0xf5f5f5, 0x171717,
                0xf87171, 0xfbbf24,
            ]
        } else {
            [
                0xffffff, 0x262626, 0x525252, 0xe5e5e5, 0xf5f5f5, 0xe5e5e5, 0x262626, 0xfafafa,
                0xb91c1c, 0x92400e,
            ]
        };
        Self {
            surface: rgb(surface).into(),
            text: rgb(text).into(),
            muted: rgb(muted).into(),
            border: rgb(border).into(),
            track: rgb(track).into(),
            hover: rgb(hover).into(),
            primary: rgb(primary).into(),
            on_primary: rgb(on_primary).into(),
            red: rgb(red).into(),
            amber: rgb(amber).into(),
        }
    }

    fn panel(&self) -> Div {
        div()
            .flex()
            .items_center()
            .bg(self.surface)
            .border_1()
            .border_color(self.border)
            .rounded(px(10.))
            .shadow_sm()
            .text_color(self.text)
            .text_size(px(13.))
            .font_family("Segoe UI")
    }

    fn key(&self, label: &'static str) -> Div {
        div()
            .border_1()
            .border_color(self.border)
            .rounded(px(4.))
            .px(px(5.))
            .text_size(px(11.))
            .text_color(self.text)
            .child(label)
    }
}

pub fn popup(bounds: Rect, scale: f32) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(bounds.x as f32 / scale), px(bounds.y as f32 / scale)),
            size(
                px(bounds.width as f32 / scale),
                px(bounds.height as f32 / scale),
            ),
        ))),
        titlebar: None,
        show: false,
        focus: false,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_minimizable: false,
        is_resizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    }
}

pub fn hwnd(window: &Window) -> anyhow::Result<HWND> {
    match HasWindowHandle::window_handle(window)
        .map_err(|error| anyhow::anyhow!("{error:?}"))?
        .as_raw()
    {
        RawWindowHandle::Win32(handle) => Ok(handle.hwnd.get() as HWND),
        _ => anyhow::bail!("GPUI did not return a Win32 window"),
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Preview {
    pub rect: Rect,
    pub title: Option<String>,
}

pub struct Picker {
    pub mode: Mode,
    pub can_pick_window: bool,
    pub preview: Option<Preview>,
    pub dragging: bool,
    pub monitor: Monitor,
    pub index: usize,
    pub actions: Sender<Action>,
    pub focus: FocusHandle,
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_window(window);
        let bounds = self.monitor.bounds;
        let scale = self.monitor.scale;
        let width = bounds.width as f32 / scale;
        let height = bounds.height as f32 / scale;
        let dims = |r: Rect| {
            (
                (r.x - bounds.x) as f32 / scale,
                (r.y - bounds.y) as f32 / scale,
                r.width as f32 / scale,
                r.height as f32 / scale,
            )
        };
        let overlay = |x, y, w, h| div().absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h));
        let dim = rgba(0x00000059);
        let actions = self.actions.clone();
        let release = actions.clone();
        let release_outside = release.clone();
        let keyboard = actions.clone();
        let index = self.index;
        let physical = move |position: gpui::Point<gpui::Pixels>, window: &Window| {
            let scale = window.scale_factor();
            (
                bounds.x + (f32::from(position.x) * scale).round() as i32,
                bounds.y + (f32::from(position.y) * scale).round() as i32,
            )
        };
        let mut root = div()
            .relative()
            .size_full()
            .overflow_hidden()
            .track_focus(&self.focus)
            .on_mouse_down(MouseButton::Left, move |event, window, _| {
                let _ = actions.send(Action::Pick(index, physical(event.position, window)));
            })
            .on_mouse_up(MouseButton::Left, move |event, window, _| {
                let _ = release.send(Action::Release(physical(event.position, window)));
            })
            .on_mouse_up_out(MouseButton::Left, move |event, window, _| {
                let _ = release_outside.send(Action::Release(physical(event.position, window)));
            })
            .on_key_down(move |event, _, cx| {
                let action = match event.keystroke.key.as_str() {
                    "escape" => Action::CancelSelection,
                    "tab" | "left" | "right" if !event.is_held => Action::SwitchMode,
                    _ => return,
                };
                cx.stop_propagation();
                let _ = keyboard.send(action);
            });
        if self.mode == Mode::Region {
            root = root.cursor_crosshair();
        }
        if let Some((preview, clipped)) = self.preview.as_ref().and_then(|preview| {
            preview
                .rect
                .intersection(bounds)
                .map(|rect| (preview, rect))
        }) {
            let (x, y, w, h) = dims(clipped);
            root = root
                .child(overlay(0., 0., width, y).bg(dim))
                .child(overlay(0., y + h, width, (height - y - h).max(0.)).bg(dim))
                .child(overlay(0., y, x, h).bg(dim))
                .child(overlay(x + w, y, (width - x - w).max(0.), h).bg(dim))
                .child(
                    overlay(x, y, w, h)
                        .border_1()
                        .border_color(rgb(0xffffff))
                        .child(div().size_full().border_1().border_color(rgba(0x000000a0))),
                );
            let label = match &preview.title {
                Some(title) => {
                    format!("{title}   {} × {}", preview.rect.width, preview.rect.height)
                }
                None => format!("{} × {}", preview.rect.width, preview.rect.height),
            };
            root = root.child(
                theme
                    .panel()
                    .absolute()
                    .left(px(x.min((width - 210.).max(0.))))
                    .top(px(if y + h + 40. <= height {
                        y + h + 6.
                    } else {
                        (y - 34.).max(0.)
                    }))
                    .max_w(px(width.clamp(1., 320.)))
                    .h(px(28.))
                    .px(px(9.))
                    .child(div().text_ellipsis().child(label)),
            );
        } else {
            root = root.bg(dim);
        }
        if self.dragging {
            return root;
        }

        let mode_button = |id, label, mode, enabled| {
            let active = self.mode == mode;
            let actions = self.actions.clone();
            let mut button = div()
                .id(id)
                .rounded(px(6.))
                .border_1()
                .border_color(if active { theme.border } else { rgba(0).into() })
                .bg(if active {
                    theme.surface
                } else {
                    rgba(0).into()
                })
                .text_color(if active { theme.text } else { theme.muted })
                .px(px(11.))
                .py(px(4.))
                .child(label);
            if enabled {
                button = button
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.hover))
                    .on_click(move |_, _, _| {
                        let _ = actions.send(Action::Mode(mode));
                    });
            } else {
                button = button.opacity(0.5);
            }
            button
        };
        root.child(
            div()
                .absolute()
                .top(px(24.))
                .w_full()
                .flex()
                .justify_center()
                .child(
                    theme
                        .panel()
                        .gap(px(10.))
                        .p(px(6.))
                        .pr(px(10.))
                        .cursor_default()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .flex()
                                .bg(theme.track)
                                .rounded(px(8.))
                                .p(px(2.))
                                .child(mode_button("region-mode", "Region", Mode::Region, true))
                                .child(mode_button(
                                    "window-mode",
                                    "Window",
                                    Mode::Window,
                                    self.can_pick_window,
                                )),
                        )
                        .child(
                            div()
                                .text_color(theme.muted)
                                .child(if self.mode == Mode::Region {
                                    "Drag to select"
                                } else {
                                    "Click a window"
                                }),
                        )
                        .child(div().h(px(18.)).w(px(1.)).bg(theme.border))
                        .child(theme.key("Tab"))
                        .child(theme.key("Esc")),
                ),
        )
    }
}

pub const HUD_WIDTH: f32 = 292.;
pub const HUD_HEIGHT: f32 = 58.;

pub struct Hud {
    pub actions: Sender<Action>,
    pub elapsed: u64,
    pub limit: u64,
    pub status: Option<&'static str>,
}

impl Render for Hud {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_window(window);
        let mut bar = theme.panel().size_full().px(px(10.)).gap(px(9.));
        if let Some(status) = self.status {
            bar = bar
                .child(div().w(px(7.)).h(px(7.)).rounded_full().bg(theme.muted))
                .child(status);
        } else {
            let remaining = self.limit.saturating_sub(self.elapsed);
            let warn = self.limit > 0 && remaining <= 30;
            let seconds = if warn { remaining } else { self.elapsed };
            let clock = format!(
                "{}:{:02}{}",
                seconds / 60,
                seconds % 60,
                if warn { " left" } else { "" }
            );
            let stop = self.actions.clone();
            let discard = self.actions.clone();
            bar = bar
                .child(div().w(px(7.)).h(px(7.)).rounded_full().bg(if warn {
                    theme.amber
                } else {
                    theme.red
                }))
                .child(
                    div()
                        .flex_1()
                        .text_color(if warn { theme.amber } else { theme.text })
                        .child(clock),
                )
                .child(
                    div()
                        .id("discard-take")
                        .cursor_pointer()
                        .rounded(px(6.))
                        .border_1()
                        .border_color(theme.border)
                        .px(px(9.))
                        .py(px(4.))
                        .text_color(theme.muted)
                        .hover(|style| style.bg(theme.track).text_color(theme.red))
                        .on_click(move |_, _, _| {
                            let _ = discard.send(Action::Discard);
                        })
                        .child("Discard"),
                )
                .child(
                    div()
                        .id("stop-take")
                        .cursor_pointer()
                        .rounded(px(6.))
                        .bg(theme.primary)
                        .text_color(theme.on_primary)
                        .px(px(13.))
                        .py(px(5.))
                        .hover(|style| style.opacity(0.85))
                        .on_click(move |_, _, _| {
                            let _ = stop.send(Action::Stop);
                        })
                        .child("Stop"),
                );
        }
        div().size_full().p(px(4.)).child(bar)
    }
}
