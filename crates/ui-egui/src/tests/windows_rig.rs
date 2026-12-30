//! Smoke test for the multi-viewport rig (`craft_ui_test_kit::windows::Windows`) the per-viewport
//! input-routing tests drive. The rig installs the craft runtime into its own context and sets a
//! process-global immediate-viewport renderer that every test in this binary shares, so this test
//! pins the rig's basic contract first: a root-only frame produces exactly the root pass's output.
//! A change in the kit, or its global state leaking into the headless tests, shows up here.

use craft_ui_test_kit::windows::Windows;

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
