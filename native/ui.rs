use std::{borrow::Cow, sync::mpsc::Sender};

use gpui::{
    App, Bounds, Context, Div, FocusHandle, FontWeight, Global, Hsla, InteractiveElement,
    IntoElement, MouseButton, ParentElement, PathBuilder, Render, StatefulInteractiveElement,
    Styled, Window, WindowAppearance, WindowBackgroundAppearance, WindowBounds, WindowKind,
    WindowOptions, canvas, div, point, px, rgb, rgba, size,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::HWND;

use crate::{Rect, windows::Monitor};

struct UiFont(&'static str);
impl Global for UiFont {}

pub fn load_inter(cx: &mut App) {
    let inter: &[u8] = include_bytes!("../assets/inter/Inter.ttf");
    let family = match cx.text_system().add_fonts(vec![Cow::Borrowed(inter)]) {
        Ok(()) => "Inter",
        Err(error) => {
            eprintln!("Could not load Inter: {error:#}");
            "Segoe UI"
        }
    };
    cx.set_global(UiFont(family));
}

pub fn font_family(cx: &App) -> &'static str {
    cx.global::<UiFont>().0
}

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
                0x242426, 0xf5f5f7, 0xb9b9c0, 0x434347, 0x18181a, 0x37373b, 0x86b9ff, 0x10213b,
                0xff6961, 0xfbbf24,
            ]
        } else {
            [
                0xf9f9fb, 0x1d1d1f, 0x55555e, 0xd8d8dd, 0xeaeaec, 0xe0e0e5, 0x0061cf, 0xffffff,
                0xcf2433, 0x92400e,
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

    fn panel(&self, cx: &App) -> Div {
        div()
            .flex()
            .items_center()
            .bg(self.surface)
            .border_1()
            .border_color(self.border)
            .rounded(px(12.))
            .shadow_sm()
            .text_color(self.text)
            .text_size(px(13.))
            .font_family(font_family(cx))
    }

    fn key(&self, label: &'static str) -> Div {
        div()
            .border_1()
            .border_color(self.border)
            .rounded(px(5.))
            .flex()
            .items_center()
            .h(px(20.))
            .px(px(5.))
            .text_size(px(11.))
            .text_color(self.muted)
            .child(label)
    }
}

fn mode_icon(mode: Mode, ink: Hsla) -> Div {
    let frame = div().relative().flex_none().w(px(13.)).h(px(10.));
    if mode == Mode::Window {
        return frame
            .rounded(px(2.))
            .border_1()
            .border_color(ink)
            .child(div().absolute().top(px(2.)).w_full().h(px(1.)).bg(ink));
    }
    // Corner marks distinguish a crop area from the window's complete frame.
    frame
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size(px(4.))
                .border_t_1()
                .border_l_1()
                .border_color(ink),
        )
        .child(
            div()
                .absolute()
                .top_0()
                .right_0()
                .size(px(4.))
                .border_t_1()
                .border_r_1()
                .border_color(ink),
        )
        .child(
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .size(px(4.))
                .border_b_1()
                .border_l_1()
                .border_color(ink),
        )
        .child(
            div()
                .absolute()
                .bottom_0()
                .right_0()
                .size(px(4.))
                .border_b_1()
                .border_r_1()
                .border_color(ink),
        )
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
    pub sample_only: bool,
    pub can_pick_window: bool,
    pub preview: Option<Preview>,
    pub dragging: bool,
    pub monitor: Monitor,
    pub index: usize,
    pub actions: Sender<Action>,
    pub focus: FocusHandle,
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
        let cancel = actions.clone();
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
                .child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, (), window, _| {
                            let left = bounds.origin.x;
                            let top = bounds.origin.y;
                            let right = left + bounds.size.width;
                            let bottom = top + bounds.size.height;
                            let hole_left = left + px(x);
                            let hole_top = top + px(y);
                            let hole_right = hole_left + px(w);
                            let hole_bottom = hole_top + px(h);
                            // Paint one scrim with a cutout so fractional scaling
                            // doesn't leave seams between adjacent rectangles.
                            let mut path = PathBuilder::fill();
                            path.move_to(point(left, top));
                            path.line_to(point(right, top));
                            path.line_to(point(right, bottom));
                            path.line_to(point(left, bottom));
                            path.close();
                            path.move_to(point(hole_left, hole_top));
                            path.line_to(point(hole_left, hole_bottom));
                            path.line_to(point(hole_right, hole_bottom));
                            path.line_to(point(hole_right, hole_top));
                            path.close();
                            if let Ok(path) = path.build() {
                                window.paint_path(path, dim);
                            }
                        },
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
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
                    .panel(cx)
                    .absolute()
                    .left(px(x.min((width - 210.).max(0.))))
                    .top(px(if y + h + 32. <= height {
                        y + h + 6.
                    } else {
                        (y - 32.).max(0.)
                    }))
                    .max_w(px(width.clamp(1., 320.)))
                    .h(px(26.))
                    .px(px(9.))
                    .text_size(px(11.))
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
            let ink = if active { theme.text } else { theme.muted };
            let actions = self.actions.clone();
            let mut button = div()
                .id(id)
                .rounded(px(7.))
                .bg(if active {
                    theme.surface
                } else {
                    rgba(0).into()
                })
                .text_color(ink)
                .flex()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .h(px(28.))
                .w(px(90.))
                .font_weight(FontWeight::MEDIUM)
                .child(mode_icon(mode, ink))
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
                .top(px(20.))
                .w_full()
                .flex()
                .justify_center()
                .child(
                    theme
                        .panel(cx)
                        .gap(px(10.))
                        .p(px(5.))
                        .cursor_default()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(5.))
                                .child(
                                    div()
                                        .flex()
                                        .bg(theme.track)
                                        .rounded(px(9.))
                                        .p(px(2.))
                                        .child(mode_button(
                                            "region-mode",
                                            "Region",
                                            Mode::Region,
                                            true,
                                        ))
                                        .child(mode_button(
                                            "window-mode",
                                            "Window",
                                            Mode::Window,
                                            self.can_pick_window,
                                        )),
                                )
                                .child(theme.key("Tab")),
                        )
                        .child(
                            div()
                                .w(px(104.))
                                .h(px(28.))
                                .flex()
                                .items_center()
                                .text_color(theme.muted)
                                .child(match (self.sample_only, self.mode) {
                                    (true, Mode::Region) => "Sample region",
                                    (true, Mode::Window) => "Sample window",
                                    (false, Mode::Region) => "Drag to select",
                                    (false, Mode::Window) => "Click a window",
                                }),
                        )
                        .child(div().h(px(18.)).w(px(1.)).bg(theme.border))
                        .child(
                            div()
                                .id("cancel-selection")
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .h(px(28.))
                                .px(px(6.))
                                .rounded(px(7.))
                                .cursor_pointer()
                                .text_color(theme.muted)
                                .hover(|style| style.bg(theme.hover).text_color(theme.text))
                                .on_click(move |_, _, _| {
                                    let _ = cancel.send(Action::CancelSelection);
                                })
                                .child("Cancel")
                                .child(theme.key("Esc")),
                        ),
                ),
        )
    }
}

pub const HUD_WIDTH: f32 = 252.;
pub const HUD_HEIGHT: f32 = 52.;

pub struct Hud {
    pub actions: Sender<Action>,
    pub elapsed: u64,
    pub limit: u64,
    pub status: Option<&'static str>,
}

impl Render for Hud {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_window(window);
        let mut bar = theme.panel(cx).size_full().px(px(8.)).gap(px(8.));
        if let Some(status) = self.status {
            bar = bar
                .child(
                    div()
                        .ml(px(4.))
                        .w(px(6.))
                        .h(px(6.))
                        .rounded_full()
                        .bg(theme.muted),
                )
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
                .child(
                    div()
                        .ml(px(4.))
                        .w(px(6.))
                        .h(px(6.))
                        .rounded_full()
                        .bg(if warn { theme.amber } else { theme.red }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_ellipsis()
                        .text_color(if warn { theme.amber } else { theme.text })
                        .child(clock),
                )
                .child(div().w(px(1.)).h(px(18.)).bg(theme.border))
                .child(
                    div()
                        .id("discard-take")
                        .cursor_pointer()
                        .flex()
                        .flex_none()
                        .items_center()
                        .h(px(30.))
                        .rounded(px(7.))
                        .px(px(8.))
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
                        .flex()
                        .flex_none()
                        .items_center()
                        .h(px(30.))
                        .rounded(px(7.))
                        .bg(theme.primary)
                        .text_color(theme.on_primary)
                        .font_weight(FontWeight::MEDIUM)
                        .gap(px(6.))
                        .px(px(11.))
                        .hover(|style| style.opacity(0.85))
                        .on_click(move |_, _, _| {
                            let _ = stop.send(Action::Stop);
                        })
                        .child(div().size(px(7.)).rounded(px(1.5)).bg(theme.on_primary))
                        .child("Stop"),
                );
        }
        div().size_full().p(px(4.)).child(bar)
    }
}
