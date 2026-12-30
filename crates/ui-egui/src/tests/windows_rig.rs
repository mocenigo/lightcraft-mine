//! Smoke tests for the multi-viewport rig (`craft_ui_test_kit::windows::Windows`) the per-viewport
//! input-routing tests drive. The rig installs the craft runtime into its own context and sets a
//! process-global immediate-viewport renderer that every test in this binary shares, so these tests
//! pin the rig's basic contracts first: a root-only frame produces exactly the root pass's output,
//! and LightCraft's framework install layers onto the runtime the rig already installed. A change in
//! the kit, or its global state leaking into the headless tests, shows up here.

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
