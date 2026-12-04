use std::{sync::mpsc, time::Duration};

use gpui::{
    AppContext, Application, Bounds, Context, Entity, InteractiveElement, IntoElement,
    ParentElement, Render, StatefulInteractiveElement, Styled, TitlebarOptions, Window,
    WindowAppearance, WindowBounds, WindowOptions, div, px, rgb, size,
};

use crate::{
    Rect,
    ui::{Action, HUD_HEIGHT, HUD_WIDTH, Hud, Mode, Picker, Preview},
    windows::{self, Monitor},
};

const STAGE: Rect = Rect {
    x: 0,
    y: 0,
    width: 516,
    height: 224,
};
const SAMPLE: Rect = Rect {
    x: 100,
    y: 82,
    width: 315,
    height: 100,
};

struct PreviewWindow {
    picker: Entity<Picker>,
    hud: Entity<Hud>,
}

pub fn run() {
    windows::enable_per_monitor_dpi();
    Application::new().run(|cx| {
        crate::ui::load_inter(cx);
        let bounds = Bounds::centered(None, size(px(552.), px(432.)), cx);
        let opened = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("gifnotjif — UI preview".into()),
                    ..Default::default()
                }),
                is_resizable: false,
                ..Default::default()
            },
            |window, cx| {
                let (actions, events) = mpsc::channel();
                let focus = cx.focus_handle();
                focus.focus(window);
                let picker = cx.new(|_| Picker {
                    mode: Mode::Region,
                    sample_only: true,
                    can_pick_window: true,
                    preview: Some(Preview {
                        rect: SAMPLE,
                        title: None,
                    }),
                    dragging: false,
                    monitor: Monitor {
                        bounds: STAGE,
                        work: STAGE,
                        scale: 1.,
                    },
                    index: 0,
                    actions: actions.clone(),
                    focus,
                });
                let hud = cx.new(|_| Hud {
                    actions,
                    elapsed: 24,
                    limit: 300,
                    status: None,
                });
                let preview = cx.new(|_| PreviewWindow { picker, hud });
                let weak = preview.downgrade();
                window
                    .spawn(cx, async move |cx| {
                        loop {
                            cx.background_executor()
                                .timer(Duration::from_millis(40))
                                .await;
                            if let Ok(action) = events.try_recv()
                                && weak
                                    .update(cx, |preview, cx| preview.action(action, cx))
                                    .is_err()
                            {
                                break;
                            }
                            if weak.upgrade().is_none() {
                                break;
                            }
                        }
                    })
                    .detach();
                preview
            },
        );
        if opened.is_err() {
            cx.quit();
        }
    });
}

impl PreviewWindow {
    fn action(&mut self, action: Action, cx: &mut Context<Self>) {
        match action {
            Action::Mode(_) | Action::SwitchMode => self.picker.update(cx, |picker, cx| {
                picker.mode = match action {
                    Action::Mode(mode) => mode,
                    Action::SwitchMode if picker.mode == Mode::Region => Mode::Window,
                    _ => Mode::Region,
                };
                let title = (picker.mode == Mode::Window).then(|| "Sample window".to_owned());
                picker.preview = Some(Preview {
                    rect: SAMPLE,
                    title,
                });
                cx.notify();
            }),
            Action::CancelSelection => self.picker.update(cx, |picker, cx| {
                picker.preview = None;
                cx.notify();
            }),
            Action::Stop | Action::Discard => self.hud.update(cx, |hud, cx| {
                hud.status = Some(if matches!(action, Action::Stop) {
                    "Encoding…"
                } else {
                    "Discarded"
                });
                cx.notify();
            }),
            Action::Pick(..) | Action::Release(_) => {}
        }
    }
}

impl Render for PreviewWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let [bg, text, muted, line, desktop, sample] = if matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ) {
            [0x171717, 0xf5f5f5, 0xa3a3a3, 0x484848, 0x292d34, 0x363c45]
        } else {
            [0xfafafa, 0x262626, 0x525252, 0xd4d4d4, 0xcdd4df, 0xf9fafb]
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(18.))
            .bg(rgb(bg))
            .text_color(rgb(text))
            .font_family(crate::ui::font_family(cx))
            .text_size(px(13.))
            .child(div().child("Selection picker"))
            .child(
                div()
                    .relative()
                    .w(px(STAGE.width as f32))
                    .h(px(STAGE.height as f32))
                    .overflow_hidden()
                    .bg(rgb(desktop))
                    .child(
                        div()
                            .absolute()
                            .left(px(SAMPLE.x as f32))
                            .top(px(SAMPLE.y as f32))
                            .w(px(SAMPLE.width as f32))
                            .h(px(SAMPLE.height as f32))
                            .p(px(12.))
                            .bg(rgb(sample))
                            .child("Sample window"),
                    )
                    .child(self.picker.clone()),
            )
            .child(
                div()
                    .flex()
                    .w(px(STAGE.width as f32))
                    .justify_between()
                    .items_center()
                    .child(div().child("Recording bar"))
                    .child(
                        div()
                            .id("reset-preview")
                            .flex_none()
                            .cursor_pointer()
                            .border_1()
                            .border_color(rgb(line))
                            .rounded(px(5.))
                            .px(px(8.))
                            .py(px(2.))
                            .hover(|style| style.bg(rgb(line)))
                            .on_click(cx.listener(|preview, _, _, cx| {
                                preview.hud.update(cx, |hud, cx| {
                                    hud.status = None;
                                    cx.notify();
                                });
                            }))
                            .child("Reset bar"),
                    ),
            )
            .child(
                div()
                    .w(px(STAGE.width as f32))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .flex_none()
                            .w(px(HUD_WIDTH))
                            .h(px(HUD_HEIGHT))
                            .child(self.hud.clone()),
                    ),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(muted))
                    .child("Preview only · no screen capture or clipboard changes"),
            )
    }
}
