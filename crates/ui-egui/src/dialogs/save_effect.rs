//! Save Effect's SDK modal shell. The application draft and existing confirm command
//! remain the only owners of preset validation and writes. Other dialogs stay unchanged.

use std::cell::Cell;

use craft::ui::contract::overlay::Outside;
use craft::ui::contract::{Bind, Props as _, ShowContainer as _};
use craft::ui::dialog::Dialog as FrameworkDialog;

use crate::LightcraftApp;
use crate::state::Dialog;

pub(super) fn active(app: &LightcraftApp, _ctx: &egui::Context) -> bool {
    matches!(app.ui.dialog, Some(Dialog::SaveEffect { .. }))
}

/// Context-only legacy callers still mount the same real SDK shell, never an egui Window.
/// The production root path below does not introduce this extra Area.
pub(super) fn show(app: &mut LightcraftApp, ctx: &egui::Context, blocked: bool) {
    egui::Area::new(egui::Id::unique("save-effect-host")).fixed_pos(ctx.content_rect().min).show(ctx, |ui| show_root(app, ui, blocked));
}

pub(super) fn show_root(app: &mut LightcraftApp, root: &mut egui::Ui, blocked: bool) {
    let Some(mut dialog @ Dialog::SaveEffect { .. }) = app.ui.dialog.clone() else { return };
    // The same explicit id the generic path gives its dialog (dialogs.rs:606), so the control
    // channel's window:"dialog" lookup reaches this mount; the family check and footer salt key on it.
    let id = super::dialog_id(&dialog);
    let at_start = dialog.clone();
    let ctx = root.ctx().clone();
    let blocked = blocked || crate::panels::library_problem::blocks_dialog_input(app);
    let title_bar = super::title_bar_band(app);
    let popup_was_open = egui::Popup::is_any_open(&ctx) || craft::ui::runtime::overlay::family(&ctx, id).len() > 1;
    let close = Cell::new(false);
    let screen = ctx.content_rect();
    let share = craft::ui::contract::overlay::ViewportShare::new(
        (1.0 - 2.0 * super::DIALOG_SCREEN_MARGIN / screen.width().max(1.0)).clamp(0.5, 1.0),
        (1.0 - 2.0 * super::DIALOG_SCREEN_MARGIN / screen.height().max(1.0)).clamp(0.5, 1.0),
    );
    let confirm = Cell::new(false);
    let footer_dialog = dialog.clone();
    // The Save body and footer own real SDK leaves. Name alone supplies the body
    // submit signal; no default-Enter route is enabled by the footer Buttons.
    let output = FrameworkDialog::new(crate::i18n::tr("New Effect Preset").to_owned())
        .id(id)
        .opened(Bind::given(true))
        .closable(false)
        .close_on_enter(false)
        .enabled(!blocked)
        .overlay(|mut overlay| {
            overlay.dismiss = overlay.dismiss.outside(Outside::Keep);
            // as wide as its content, within the window less its margins, like every other dialog
            overlay.fit = craft::ui::contract::overlay::OverlayFit::ContentCapped(share);
            overlay
        })
        .footer(|ui, _| {
            let sam = super::SamState::of(app);
            let can_confirm = super::can_confirm(app, &footer_dialog, false);
            let primary = can_confirm && super::confirm_style(&footer_dialog) == super::ConfirmStyle::Primary;
            // Display and actual SDK Tab registration stay Cancel then Create; the framework's footer lays them out
            // at the dialog's right edge, as every other dialog's.
            let buttons = [
                super::FooterSpec {
                    label: crate::i18n::tr(super::cancel_label(app, &footer_dialog, &sam)).to_owned(),
                    name: "button:dialogCancel".into(),
                    enabled: true,
                    primary: false,
                },
                super::FooterSpec {
                    label: crate::i18n::tr(&super::ok_label(app, &footer_dialog, false, &sam)).to_owned(),
                    name: "button:dialogOk".into(),
                    enabled: can_confirm,
                    primary,
                },
            ];
            if let Some(at) = super::footer_buttons(ui, id, &buttons) {
                if at == 0 {
                    close.set(true);
                } else {
                    confirm.set(true);
                }
            }
        })
        // An OS window of its own where the host opens windows; the layer above is the fallback elsewhere.
        .viewport_with(super::native_window_spec())
        .show(root, |ui, _| {
            // the dialog is as wide as its body asks: a fixed width, not the whole window
            ui.set_width(crate::panels::mask_effects::SAVE_BODY_WIDTH);
            ui.spacing_mut().item_spacing.y = craft::ui::runtime::env::Env::of(ui).tokens.space.gap.item;
            if let Dialog::SaveEffect { name, group, fields, amount, brush } = &mut dialog {
                let submitted = crate::panels::mask_effects::save_body(app, ui, name, group, fields, amount, brush);
                confirm.set(confirm.get() || submitted);
            }
        });
    if root.is_sizing_pass() || craft::ui::runtime::measure::active(&ctx) {
        return;
    }
    // Register in the window the dialog mounted in, when it mounted one (viewport_of resolves now
    // that every dialog registers .id(dialog_id(&dlg))); headless and layer-fallback hosts resolve
    // none and keep the caller's registry, byte-identical to register_response.
    let window_viewport = craft::ui::runtime::windows::WindowHost::of(&ctx).viewport_of(id).unwrap_or(ctx.viewport_id());
    crate::widgets::register_response_in(window_viewport, "dialog:window", output.response.rect, &output.response);
    if !super::opens_own_window(root)
        && !popup_was_open
        && let Some(band) = title_bar
    {
        super::title_bar_handle(&ctx, band, output.response.rect);
    }
    if blocked {
        ctx.data_mut(|data| data.remove_temp::<bool>(egui::Id::unique("dialog-backdrop-press")));
    } else {
        close.set(close.get() || output.closed.is_some());
        if app.ui.settings.close_dialogs_outside && super::clicked_backdrop(&ctx, output.response.rect, title_bar, popup_was_open) {
            close.set(true);
        }
        if confirm.get() {
            close.set(close.get() || super::confirmed(app, &ctx, &mut dialog));
        }
    }
    // A command may replace the dialog. Never overwrite that handoff with our old draft.
    if app.ui.dialog.as_ref().is_some_and(|now| *now != at_start) {
        return;
    }
    if !close.get() && !blocked {
        // Context callbacks hold egui's lock. Read the frame before the write
        // callback rather than recursively acquiring a read lock inside data_mut.
        let frame = ctx.cumulative_frame_nr();
        ctx.data_mut(|data| data.insert_temp(egui::Id::unique(super::BACKDROP_SHOWN), frame));
    }
    if close.get() {
        let popup = egui::Id::unique("lightcraft.save-effect.group-popup");
        ctx.data_mut(|data| {
            data.remove_temp::<bool>(popup);
            data.remove_temp::<u64>(popup.with("shown-pass"));
        });
    }
    app.ui.dialog = if close.get() { None } else { Some(dialog) };
}
