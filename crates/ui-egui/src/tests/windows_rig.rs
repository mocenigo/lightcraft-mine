//! Smoke tests for the multi-viewport rig (`craft_ui_test_kit::windows::Windows`) the per-viewport
//! input-routing tests drive. The rig installs the craft runtime into its own context and sets a
//! thread-local immediate-viewport renderer (pinned egui context.rs:69-71), so these tests
//! pin the rig's basic contracts first: a root-only frame produces exactly the root pass's output,
//! and LightCraft's framework install layers onto the runtime the rig already installed. A change in
//! the kit shows up here.

use craft_ui_test_kit::windows::Windows;

use crate::{LightcraftApp, Services};

#[test]
fn a_root_only_frame_produces_only_the_root_pass() {
    let windows = Windows::new();
    let out = windows.frame(vec![], vec![], |ui| {
        ui.label("smoke");
    });
    // The rig records the root's pass unconditionally; no child viewport opened, so no child pass ran.
    let passes: Vec<egui::ViewportId> = out.trees.iter().map(|(id, _)| *id).collect();
    assert_eq!(passes, vec![egui::ViewportId::ROOT], "only the root pass ran");
    let painted: Vec<&str> = out.texts.iter().flat_map(|(_, texts)| texts.iter().map(|text| text.text.as_str())).collect();
    assert!(painted.contains(&"smoke"), "the root pass painted the label: {painted:?}");
}

#[test]
fn the_app_framework_installs_into_the_rigs_context() {
    // The rig installed the craft runtime on its own context before any pass (fork windows.rs:546).
    // LightCraft's install must tolerate that — install_runtime_for_host maps AlreadyInstalled to Ok
    // (app.rs:54) and egui's add_plugin skips a re-added plugin's setup (pinned egui plugin.rs:216) —
    // and layer its own plugins, font notice, completion and shell state on top.
    let windows = Windows::new();
    let app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), Services::default());
    let installed = app.try_install_framework(&windows.ctx);
    assert!(installed.is_ok(), "the app installs into the rig's context: {installed:?}");
    // Headless::step reinstalls every frame (headless.rs:468), so the install must be idempotent.
    let again = app.try_install_framework(&windows.ctx);
    assert!(again.is_ok(), "the install is idempotent: {again:?}");
}

/// One rig frame driving the app the way Headless::step's closure does (headless.rs:478-483):
/// the panel reset, then logic and the UI pass. Returns what the frame sent out.
fn app_pass(windows: &Windows, app: &mut LightcraftApp) -> craft_ui_test_kit::windows::Out {
    windows.frame(vec![], vec![], |ui| {
        crate::panels::left::reset_local_listing_pending(ui.ctx());
        app.logic(ui.ctx());
        app.ui(ui);
    })
}

#[test]
fn the_app_draws_its_second_frame_in_the_rig() {
    // HeadlessView::new installs LightCraft's fonts and theme on its fresh context
    // (headless.rs:115-118); the rig's context needs the same before the app's first pass.
    let windows = Windows::new();
    crate::theme::install_fonts(&windows.ctx);
    crate::theme::apply(&windows.ctx);
    let mut app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), Services::default());
    app.install_framework(&windows.ctx);
    // ensure_fonts (frame.rs:35) installs the UI fonts on its first call and marks fonts_ready
    // only from its second (frame.rs:64); app.ui draws nothing until then (app.rs:1647), so the
    // first frame primes and the second draws.
    app_pass(&windows, &mut app);
    assert!(!app.fonts_ready, "the first pass primes the fonts");
    let out = app_pass(&windows, &mut app);
    assert!(app.fonts_ready, "the second pass marks the fonts ready");
    let painted = out.shapes.iter().any(|(id, shapes)| *id == egui::ViewportId::ROOT && !shapes.is_empty());
    assert!(painted, "the app painted the main window");
}

#[test]
fn a_dialog_mounts_a_window_of_its_own_in_the_rig() {
    let windows = Windows::new();
    crate::theme::install_fonts(&windows.ctx);
    crate::theme::apply(&windows.ctx);
    let mut app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), Services::default());
    app.install_framework(&windows.ctx);
    // Tests open dialogs by state (drop_import.rs:253); set before the first frame so the startup
    // dialog dueing in ensure_fonts (frame.rs:77) sees ui.dialog taken and stands down. WhatsNew
    // takes the generic path, where the app sets the dialog component's id to dialog_id(&dlg)
    // (dialogs.rs:543, :606) and the fork uses that id verbatim as the component id (fork
    // props.rs:108, steps/id.rs:81), so viewport_of(dialog_id) resolves exactly when the mount
    // happens — the same lookup the control channel's window:"dialog" resolves. About takes the
    // custom path and was tried first: before the id fix (5cd5298d0) its component id was derived
    // (fork about.rs:416 builds the component with automation_key only), so viewport_of(dialog_id)
    // could not resolve; the id fix gave the custom paths the same explicit .id(dialog_id(&dlg)),
    // which the increment-8 test below relies on.
    app.ui.dialog = Some(crate::state::Dialog::WhatsNew);
    let id = crate::dialogs::dialog_id(&crate::state::Dialog::WhatsNew);
    let expected = egui::ViewportId::from_hash_of(id);
    let host = craft::ui::runtime::windows::WindowHost::of(&windows.ctx);
    // The fonts contract holds the UI pass until the second frame (frame.rs:64, app.rs:1647), and
    // the dialog mounts in the pass that first draws it; if the host advertises no viewports the
    // dialog keeps its fallback layer and this never resolves.
    for _ in 0..5 {
        app_pass(&windows, &mut app);
        if host.viewport_of(id) == Some(expected) {
            break;
        }
    }
    assert_eq!(host.viewport_of(id), Some(expected), "the dialog mounted a window of its own");
    assert!(expected != egui::ViewportId::ROOT, "the dialog's window is not the main window");
    // is_open reads the viewports the last root input reported (fork viewports.rs:397), and the rig
    // lists a child in an input only from the frame after its pass ran: the root input is built
    // before the pass (windows.rs:755) while the child joins CHILDREN when its nested pass runs
    // (windows.rs:383). viewport_of resolving records the mount (Record.kind, windows.rs:695) but
    // not the host's report, so one more frame with the window open comes before checking it; that
    // frame's out.trees also shows the child's pass running nested in the root's (render_child).
    let out = app_pass(&windows, &mut app);
    assert!(host.is_open(expected), "the dialog's window is open");
    assert!(
        out.trees.iter().any(|(viewport, _)| *viewport == expected),
        "the dialog's window ran a pass of its own"
    );
}

/// Sends one control request the way Headless::send does (headless.rs:670) and runs rig frames
/// until it is answered, the way Headless::request loops (headless.rs:678-690).
fn control_request(windows: &Windows, app: &mut LightcraftApp, tx: &std::sync::mpsc::Sender<crate::ControlRequest>, method: &str, params: serde_json::Value) -> serde_json::Value {
    let (req, rx) = crate::ControlRequest::new(method, params);
    assert!(tx.send(req).is_ok(), "control channel open");
    let start = std::time::Instant::now();
    loop {
        app_pass(windows, app);
        if let Ok(reply) = rx.try_recv() {
            return reply;
        }
        assert!(start.elapsed() < std::time::Duration::from_secs(10), "control request {method} is answered");
    }
}

#[test]
fn the_control_channel_answers_in_the_rig() {
    let windows = Windows::new();
    crate::theme::install_fonts(&windows.ctx);
    crate::theme::apply(&windows.ctx);
    let (tx, rx) = std::sync::mpsc::channel::<crate::ControlRequest>();
    let mut app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), Services::default()).with_control(rx);
    app.install_framework(&windows.ctx);
    // A read-only method answers from drain_control inside logic (app/control.rs:10, control.rs:805),
    // so the request/reply plumbing is proven here without any input routing (increment 7).
    let reply = control_request(&windows, &mut app, &tx, "ui.inspect", serde_json::json!({}));
    assert_eq!(reply["ok"], true, "ui.inspect answered: {reply}");
}

#[test]
fn a_click_into_the_dialog_window_reaches_the_dialogs_own_pass() {
    let windows = Windows::new();
    crate::theme::install_fonts(&windows.ctx);
    crate::theme::apply(&windows.ctx);
    let (tx, rx) = std::sync::mpsc::channel::<crate::ControlRequest>();
    let mut app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), Services::default()).with_control(rx);
    app.install_framework(&windows.ctx);
    // WhatsNew takes the generic path, so its mount registers under dialog_id(&dlg) (inc5) and its
    // footer Close button registers as "button:dialogOk" in the dialog window's own registry: footer
    // buttons are registered from inside the component's show (dialogs.rs:418), which for a viewport
    // mount runs in the dialog window's pass. WhatsNew is informational (dialogs/frame.rs:209), so
    // Close is its only footer button, named button:dialogOk and enabled (dialogs.rs:461-485,
    // :1193-1203, :1241).
    app.ui.dialog = Some(crate::state::Dialog::WhatsNew);
    let id = crate::dialogs::dialog_id(&crate::state::Dialog::WhatsNew);
    let expected = egui::ViewportId::from_hash_of(id);
    let host = craft::ui::runtime::windows::WindowHost::of(&windows.ctx);
    for _ in 0..5 {
        app_pass(&windows, &mut app);
        if host.viewport_of(id) == Some(expected) {
            break;
        }
    }
    assert_eq!(host.viewport_of(id), Some(expected), "the dialog mounted a window of its own");
    // target_viewport requires is_open (control.rs:1293), which the rig reports one frame after the
    // mount (inc5): one more frame before the request is admitted.
    app_pass(&windows, &mut app);
    assert!(host.is_open(expected), "the dialog's window is open");
    // Pointer-based end-to-end: the click is injected into the dialog window's own lane
    // (control.rs:1323 inject_into_window), its geometry resolved against that window's own
    // registrations (widget_rect_in), and replied once that window's pass consumed the steps
    // (app/control.rs:528 reply_injected_gestures).
    let reply = control_request(
        &windows,
        &mut app,
        &tx,
        "ui.clickWidget",
        serde_json::json!({ "window": "dialog", "id": "button:dialogOk" }),
    );
    assert_eq!(reply["ok"], true, "the click into the dialog window was delivered: {reply}");
    assert!(!reply["result"]["rect"].is_null(), "the reply carries the rect resolved in that window: {reply}");
    // The Close button fired in the dialog's own pass, so the app closed the dialog...
    assert!(app.ui.dialog.is_none(), "the dialog's Close button was pressed in its own window");
    // ...and the main window's synthetic queue was never used: the input went through the
    // framework's per-viewport lane, not the ROOT path.
    assert!(app.synthetic.is_empty(), "the ROOT synthetic queue was never used");
}

#[test]
fn a_custom_path_dialogs_window_registers_in_its_own_window() {
    let windows = Windows::new();
    crate::theme::install_fonts(&windows.ctx);
    crate::theme::apply(&windows.ctx);
    let (tx, rx) = std::sync::mpsc::channel::<crate::ControlRequest>();
    let mut app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), Services::default()).with_control(rx);
    app.install_framework(&windows.ctx);
    // About takes the custom show_root path (dialogs.rs:2650). The id fix (5cd5298d0) registers its
    // component under dialog_id(&About), so its mount resolves like the generic path's, and inc8
    // registers its post-show widgets in the mount window's registry (register_response_in,
    // widgets.rs) instead of the main window's: the response the custom path registers was created
    // in the dialog's own pass, so its rect is already in that window's points.
    app.ui.dialog = Some(crate::state::Dialog::About);
    let id = crate::dialogs::dialog_id(&crate::state::Dialog::About);
    let expected = egui::ViewportId::from_hash_of(id);
    let host = craft::ui::runtime::windows::WindowHost::of(&windows.ctx);
    for _ in 0..5 {
        app_pass(&windows, &mut app);
        if host.viewport_of(id) == Some(expected) {
            break;
        }
    }
    assert_eq!(host.viewport_of(id), Some(expected), "About mounted a window of its own (id fix)");
    // target_viewport requires is_open (control.rs:1293), reported one frame after the mount (inc5).
    app_pass(&windows, &mut app);
    assert!(host.is_open(expected), "About's window is open");
    // inc8: the dialog window's rect is registered in the dialog window's registry...
    assert!(
        app.window_widgets.get(&expected).is_some_and(|(rects, _)| rects.iter().any(|(w, _)| w == "dialog:window")),
        "About's window rect registered in the dialog window's registry"
    );
    // ...and no longer in the main window's registry.
    assert!(
        !app.widgets.iter().any(|(w, _)| w == "dialog:window"),
        "the main window's registry no longer carries the dialog window's rect"
    );
    // The ROOT-path widget lookup fails closed with the clear message while About is mounted...
    let reply = control_request(&windows, &mut app, &tx, "ui.clickWidget", serde_json::json!({ "id": "dialog:window" }));
    assert_eq!(reply["ok"], false, "ROOT-path lookup refuses while About is mounted: {reply}");
    assert!(
        reply["error"].as_str().is_some_and(|e| e.contains("no widget")),
        "the refusal names the missing widget: {reply}"
    );
    // ...and the dialog-window path resolves the same id in the dialog window's own registry,
    // injecting the click into that window's lane (app.synthetic stays empty).
    let reply = control_request(
        &windows,
        &mut app,
        &tx,
        "ui.clickWidget",
        serde_json::json!({ "window": "dialog", "id": "dialog:window" }),
    );
    assert_eq!(reply["ok"], true, "window:\"dialog\" resolves About's window rect: {reply}");
    assert!(!reply["result"]["rect"].is_null(), "the reply carries the rect resolved in that window: {reply}");
    assert!(app.synthetic.is_empty(), "the ROOT synthetic queue was never used");
}
