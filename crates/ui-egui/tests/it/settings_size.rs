//! The Settings dialog keeps its size while its filter is typed in (#7444): the shell gives the dialog
//! an explicit size on a resizable fit, so the measured content no longer sizes it and what the filter
//! finds — a different width and height every keystroke — cannot resize it. Every dialog also mounts in
//! an OS window of its own where the host opens windows, with the in-layer presentation as the
//! framework's fallback everywhere else.
#[cfg(target_os = "macos")]
use craft::behavior::PointerButton;
#[cfg(target_os = "macos")]
use craft::keymap::Mods;
#[cfg(target_os = "macos")]
use craft::ui::runtime::windows::WindowHost;
use egui::vec2;
use egui_kittest::{Harness, kittest::Queryable};
use lightcraft_ui_egui::{LightcraftApp, Services};

/// A renderer like the desktop host's: a window mounted in an OS viewport of its own runs its pass
/// nested in the main window's pass, in its own window's points. Input the automation channel queues
/// for that window (`WindowHost::inject_*`) is delivered by the runtime's input hook on each of that
/// window's passes, so the renderer forwards no events itself.
fn render_child(ctx: &egui::Context, viewport: egui::ImmediateViewport<'_>) {
    let mut show = viewport.viewport_ui_cb;
    let mut input = egui::RawInput {
        viewport_id: viewport.ids.this,
        time: Some(ctx.input(|i| i.time)),
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1500.0, 950.0))),
        ..Default::default()
    };
    input.viewports.insert(viewport.ids.this, egui::ViewportInfo { parent: Some(viewport.ids.parent), ..Default::default() });
    let mut output = ctx.run_ui(input, |ui| show(ui));
    output.textures_delta.clear();
}

fn harness() -> Harness<'static, LightcraftApp> {
    let mut app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), Services { png: None, ..Default::default() });
    app.headless_host = true;
    // The framework runtime is installed before the first pass, as the app's host does, and with it the
    // immediate viewport renderer a host that opens windows of their own installs: without one egui
    // embeds every mount and the framework's mount guard refuses it. An embedding host never consults it.
    let mut builder = Harness::builder()
        .with_size(vec2(1500.0, 950.0))
        .with_context_setup(|ctx| {
            LightcraftApp::new(lightcraft_engine::Session::new(), Services::default()).install_framework(ctx);
            egui::Context::set_immediate_viewport_renderer(render_child);
        });
    if lightcraft_engine::CRAFT_FONTS.is_empty() {
        builder = builder.allow_missing_glyphs();
    }
    let mut h = builder.build_ui_state(
        |ui, app: &mut LightcraftApp| {
            app.logic(&ui.ctx().clone());
            app.ui(ui);
        },
        app,
    );
    h.run_steps(10);
    h
}

/// The rect the open dialog registered as its window in the last completed frame.
fn dialog_window(h: &Harness<'_, LightcraftApp>) -> egui::Rect {
    h.state().widgets.iter().find(|(id, _)| id == "dialog:window").map(|(_, rect)| *rect).expect("the open dialog registers its window")
}

/// The dialog's size before and after typing in the filter, which must not change it.
fn assert_same_size(before: egui::Rect, after: egui::Rect, what: &str) {
    assert!((after.size() - before.size()).length() <= 0.5, "{what} resized the dialog from {:?} to {:?}", before.size(), after.size());
}

/// The filter field and the tab buttons — drawn above the page's own scroll, so always visible — stay
/// inside the dialog's window: what the filter finds may clip at the window's edge, the controls may not
/// (#7444: a long match must not leave the body laid out at the width it needed once the filter is cleared).
fn assert_controls_inside(h: &Harness<'_, LightcraftApp>, what: &str) {
    let window = dialog_window(h);
    let mut checked = 0;
    for (id, rect) in &h.state().widgets {
        if id == "field:settingsFilter" || id.starts_with("button:settingsTab-") {
            checked += 1;
            assert!(
                rect.min.x >= window.min.x - 0.5
                    && rect.max.x <= window.max.x + 0.5
                    && rect.min.y >= window.min.y - 0.5
                    && rect.max.y <= window.max.y + 0.5,
                "{what}: {id} at {rect:?} escapes the dialog window {window:?}"
            );
        }
    }
    assert!(checked > 0, "{what}: no filter field or tab button is registered");
}

#[test]
fn typing_in_the_filter_does_not_resize_the_dialog() {
    let mut h = harness();
    h.state_mut().run("app.settings", serde_json::json!({ "tab": "general" })).expect("Settings opens");
    h.run_steps(8);
    let before = dialog_window(&h);
    // "portable" is found in one section of one tab only, and the text that matches it is a long sentence
    // the result row draws on one line: content-driven sizing would widen the dialog to it (#7444).
    h.get_by_label("Filter settings").click();
    h.run_steps(2);
    h.get_by_label("Filter settings").type_text("portable");
    h.run_steps(8);
    assert!(h.state().widgets.iter().any(|(id, _)| id.starts_with("settingsFound:")), "the filter lists what it found");
    assert_same_size(before, dialog_window(&h), "typing in the filter");
    // While the long match is listed, only it may clip: the filter field and the tab bar keep their layout.
    assert_controls_inside(&h, "the long match listed");
    // A filter that finds nothing changes the content just as much, and the size no more.
    h.get_by_label("Filter settings").type_text("zqx");
    h.run_steps(8);
    assert_same_size(before, dialog_window(&h), "a filter that finds nothing");
    // Escape empties the filter (the Settings window takes the key, so the dialog stays open). Clearing it
    // must not leave the body laid out at the width the long match needed: the controls stay inside.
    h.key_press(egui::Key::Escape);
    h.run_steps(8);
    assert!(!h.state().widgets.iter().any(|(id, _)| id.starts_with("settingsFound:")), "Escape empties the filter, so nothing is listed");
    assert_controls_inside(&h, "the filter cleared");
}

/// The dim area the shell paints under an in-layer dialog, as a layer id.
fn dim_layer() -> egui::LayerId {
    egui::LayerId::new(egui::Order::Middle, egui::Id::unique("dialog-dim"))
}

/// A widget's rect in the window that drew it, from the per-window registries the app publishes: a
/// dialog mounted in an OS window of its own registers there, in its own window's points, not in the
/// main window's `widgets`. These are the registries the control channel's `ui.clickWidget` resolves
/// (`control::widget_rect_in`); kittest's own queries see the main window's pass only, so they cannot
/// reach a mounted dialog.
#[cfg(target_os = "macos")]
fn window_widget(h: &Harness<'_, LightcraftApp>, id: &str) -> Option<(egui::ViewportId, egui::Rect)> {
    h.state().window_widgets.iter().find_map(|(viewport, (rects, _))| {
        rects.iter().rev().find(|(widget, _)| widget == id).map(|(_, rect)| (*viewport, *rect))
    })
}

/// On a host that opens windows of its own — egui not embedding viewports, as the desktop host sets —
/// a dialog mounts in an OS window of its own: the main window is no longer dimmed under it (the
/// framework blocks it as app-modal instead), and the dialog still works through the mount. On an
/// embedding host (headless, web) the in-layer presentation, dim included, is unchanged. MacOS only:
/// on other desktop platforms whether dialogs open windows is the library's policy, still to be decided.
#[cfg(target_os = "macos")]
#[test]
fn a_dialog_dims_the_main_window_only_while_it_shares_it() {
    let dim_shown = |h: &Harness<'_, LightcraftApp>| h.ctx.memory(|m| m.areas().is_visible(&dim_layer()));

    // The embedding host (headless, web): the dialog shares the main window and dims it.
    let mut h = harness();
    h.state_mut().run("app.settings", serde_json::json!({ "tab": "general" })).expect("Settings opens");
    h.run_steps(8);
    assert!(dim_shown(&h), "the in-layer dialog dims the main window under it");

    // A host that opens windows: the dialog mounts in an OS window of its own, floating above the main
    // window, which the framework blocks as app-modal — nothing under the dialog to dim — and the
    // dialog still works through the mount. Its widgets register in its own window's registry and its
    // input goes to that window through the same injection the control channel uses for `ui.clickWidget`
    // and `ui.text`; kittest's queries and events reach the main window's pass only, so they cannot
    // drive a mounted dialog.
    let mut h = harness();
    h.ctx.set_embed_viewports(false);
    h.state_mut().run("app.settings", serde_json::json!({ "tab": "general" })).expect("Settings opens");
    h.run_steps(8);
    assert!(!dim_shown(&h), "a dialog in an OS window of its own does not dim the main window");
    let (window, field) = window_widget(&h, "field:settingsFilter").expect("the mounted dialog registers its filter field in its own window");
    let host = WindowHost::of(&h.ctx);
    host.inject_click(window, field.center(), PointerButton::Primary, 1, Mods::NONE, false);
    h.run_steps(8);
    host.inject_text(window, "cache");
    h.run_steps(8);
    let found = h.state().window_widgets.get(&window).is_some_and(|(rects, _)| rects.iter().any(|(id, _)| id.starts_with("settingsFound:")));
    assert!(found, "the filter works through the viewport mount");
}
