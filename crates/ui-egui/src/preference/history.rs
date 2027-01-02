//! One history for the open Preferences dialog. Apply changes the committed baseline,
//! so a step restores only the editable values and leaves that baseline in place.

mod values;

use std::sync::Arc;

use craft_behavior::edit_history::{EditHistory, Step};
use craft_behavior::{CancelReason, EditEvent, Mixed};
use craft_ui::contract::{BodyCx, Politeness, Remember as _, announce};
use craft_ui::patterns::preferences::PreferencesState;
use craft_ui::runtime::commands::Commands as _;
use egui::Ui;

use super::PrefsDraft;
use crate::i18n::tr;
use values::Values;

// Adjacent edits share their snapshots unless Apply brought in an independent change
type Change = (Arc<Values>, Arc<Values>);

#[derive(Clone)]
struct History {
    steps: EditHistory<Change>,
    cursor: Change,
    settled: Arc<Values>,
}

impl History {
    fn new(model: &PrefsDraft<'_>) -> Self {
        let settled = Arc::new(Values::read(model));
        let cursor = (settled.clone(), settled.clone());
        Self { steps: EditHistory::new(&cursor), cursor, settled }
    }
}

/// Use the dialog's command scope so a text field gets its own Undo first.
pub(super) fn take(ui: &Ui, cx: &mut BodyCx<'_>, model: &mut PrefsDraft<'_>, page: &mut PreferencesState) {
    if ui.is_sizing_pass() || craft_ui::runtime::measure::active(ui.ctx()) {
        return;
    }

    let mut history = cx.memory::<Option<History>>().take();
    let state = &mut model.app.ui.preferences;
    if std::mem::take(&mut state.start_history) {
        state.pending_edit = false;
        history = None;
    }
    if std::mem::take(&mut state.applied)
        && let Some(history) = &mut history
    {
        history.settled = Arc::new(Values::read(model));
    }

    let mut history = history.unwrap_or_else(|| History::new(model));
    while let Some(step) = cx.take_step(history.steps.can_undo(), history.steps.can_redo()) {
        let previous = history.cursor.clone();
        if history.steps.step(&mut history.cursor, step) {
            craft_ui::runtime::edit::cancel_all(ui.ctx(), CancelReason::UndoDuringGesture);
            // Undo reverses the edit we left. Redo reapplies the edit we entered
            let (from, to) = if step == Step::Undo { (&previous.1, &previous.0) } else { (&history.cursor.0, &history.cursor.1) };
            to.restore(from, model);
            history.settled = Arc::new(Values::read(model));
            model.app.ui.preferences.pending_edit = false;
            page.error = None;
            let message = if step == Step::Undo { tr("Preference change undone") } else { tr("Preference change redone") };
            announce(ui.ctx(), message, Politeness::Polite);
        }
    }
    *cx.memory() = Some(history);
}

/// Read the snapshot only when a row changed, once at the end of a drag or typing run.
pub(super) fn record(ui: &Ui, cx: &mut BodyCx<'_>, model: &mut PrefsDraft<'_>) {
    if ui.is_sizing_pass() || craft_ui::runtime::measure::active(ui.ctx()) || !std::mem::take(&mut model.app.ui.preferences.pending_edit) {
        return;
    }

    let Some(history) = cx.memory::<Option<History>>() else { return };
    let next = Values::read(model);
    if next != *history.settled {
        history.cursor = (history.settled.clone(), Arc::new(next));
        history.settled = history.cursor.1.clone();
        history.steps.record(&EditEvent::set(Mixed::Mixed, history.cursor.clone(), tr("Preferences").into(), None));
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use crate::{MaterialCraftApp, UiState};
    use egui::accesskit::{Role, Toggled};
    use egui::{Key, Modifiers};
    use egui_kittest::{
        Harness,
        kittest::{NodeT as _, Queryable as _},
    };

    fn open(configure: impl FnOnce(&mut MaterialCraftApp)) -> Harness<'static, MaterialCraftApp> {
        let mut app = MaterialCraftApp::headless(materialcraft_engine::new_session(), UiState::default());
        app.ui.windows.home = false;
        app.ui.library_category = "Graph items".into();
        app.run("graph.node.add", serde_json::json!({"def": "uniform", "at": [0, 0]})).unwrap();
        configure(&mut app);
        let mut harness = Harness::builder().with_size(egui::vec2(1600.0, 960.0)).build_eframe(|cc| {
            MaterialCraftApp::install_headless_runtime(&cc.egui_ctx, None).unwrap();
            app
        });
        harness.run_steps(4);
        harness.state_mut().ui.windows.preferences = true;
        harness.run_steps(4);
        harness
    }

    fn press(harness: &mut Harness<'_, MaterialCraftApp>, key: Key) {
        harness.key_press_modifiers(Modifiers::COMMAND, key);
        harness.run_steps(4);
    }

    fn click(harness: &mut Harness<'_, MaterialCraftApp>, role: Role, label: &str) {
        harness.get_by_role_and_label(role, label).click();
        harness.run_steps(4);
    }

    const INVERT: &str = "Invert zoom in views";

    fn inverted(harness: &Harness<'_, MaterialCraftApp>) -> bool {
        harness.get_by_role_and_label(Role::CheckBox, INVERT).accesskit_node().data().toggled() == Some(Toggled::True)
    }

    fn clean(harness: &Harness<'_, MaterialCraftApp>) -> bool {
        harness.get_by_role_and_label(Role::Button, "Apply").accesskit_node().is_disabled()
    }

    #[test]
    fn undo_across_apply_is_staged_and_closing_ends_the_chain() {
        let mut harness = open(|_| {});
        let original = inverted(&harness);
        let graph = harness.state().session.history();
        click(&mut harness, Role::CheckBox, INVERT);
        click(&mut harness, Role::Button, "Apply");
        assert_ne!(harness.state().ui.prefs.invert_zoom, original);
        assert!(clean(&harness));

        press(&mut harness, Key::Z);
        assert_eq!(inverted(&harness), original);
        assert!(!clean(&harness));
        assert_ne!(harness.state().ui.prefs.invert_zoom, original);
        press(&mut harness, Key::Y);
        assert_ne!(inverted(&harness), original);
        assert!(clean(&harness));

        press(&mut harness, Key::Z);
        click(&mut harness, Role::Button, "Cancel");
        assert!(!harness.state().ui.windows.preferences);
        harness.state_mut().ui.windows.preferences = true;
        harness.run_steps(4);
        press(&mut harness, Key::Z);
        assert_ne!(inverted(&harness), original);
        assert!(clean(&harness));
        assert_eq!(harness.state().session.history(), graph, "the document keeps its own history");
    }

    #[test]
    fn undo_keeps_independent_changes_merged_by_apply() {
        let mut harness = open(|_| {});
        let original = inverted(&harness);
        let grid = harness.state().ui.prefs.grid_size + 1;
        let staged_grid = |h: &Harness<'_, MaterialCraftApp>| h.state().ui.preferences.draft.as_ref().unwrap().prefs.grid_size;
        click(&mut harness, Role::CheckBox, INVERT);
        harness.state_mut().run("graph.grid.size", serde_json::json!({"size": grid})).unwrap();
        click(&mut harness, Role::Button, "Apply");
        assert_eq!(staged_grid(&harness), grid);

        press(&mut harness, Key::Z);
        assert_eq!(inverted(&harness), original);
        assert_eq!(staged_grid(&harness), grid);
        press(&mut harness, Key::Y);
        assert!(clean(&harness));

        click(&mut harness, Role::CheckBox, INVERT);
        press(&mut harness, Key::Z);
        assert!(clean(&harness));
        assert_eq!(staged_grid(&harness), grid);
        press(&mut harness, Key::Z);
        click(&mut harness, Role::Button, "Apply");
        assert_eq!(harness.state().ui.prefs.invert_zoom, original);
        assert_eq!(harness.state().session.grid_size, grid);
    }

    #[test]
    fn undo_in_search_leaves_settings_alone_and_reset_is_an_edit() {
        let mut harness = open(|_| {});
        click(&mut harness, Role::CheckBox, INVERT);
        click(&mut harness, Role::TextInput, "Search settings");
        harness.event(egui::Event::Text("Invert".into()));
        harness.run_steps(4);
        assert!(!harness.state().ui.preferences.window.search.is_empty());
        assert!(harness.query_by_role_and_label(Role::Button, "Reset Section").is_none());

        press(&mut harness, Key::Z);
        assert!(harness.state().ui.preferences.window.search.is_empty());
        assert!(!clean(&harness));
        harness.get_by_role_and_label(Role::Button, "Reset Section").scroll_to_me();
        harness.run_steps(6);
        click(&mut harness, Role::Button, "Reset Section");
        assert!(clean(&harness));
        press(&mut harness, Key::Z);
        assert!(!clean(&harness));
        press(&mut harness, Key::Z);
        assert!(clean(&harness));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn agent_steps_share_the_chain_but_never_commit_consent() {
        let mut harness = open(|app| {
            app.agents = Some(crate::agents::Agents::new(
                None,
                "MaterialCraft test".into(),
                craft_automation::agents::AgentSwitch::fixed(false, false),
                Default::default(),
                Box::new(|_| panic!("undo or redo tried to save agent settings")),
            ));
        });
        click(&mut harness, Role::CheckBox, INVERT);
        click(&mut harness, Role::ListItem, "AI Agents");
        click(&mut harness, Role::CheckBox, "Let AI agents use this window");
        assert!(harness.state().agents.as_ref().unwrap().edited().unwrap().connect_agents);

        press(&mut harness, Key::Z);
        assert!(harness.state().agents.as_ref().unwrap().edited().is_none());
        assert!(!clean(&harness), "the earlier edit on General is still pending");
        press(&mut harness, Key::Z);
        assert!(clean(&harness));
        press(&mut harness, Key::Y);
        press(&mut harness, Key::Y);
        let agents = harness.state().agents.as_ref().unwrap();
        assert!(agents.edited().unwrap().connect_agents);
        assert!(!agents.settings().connect_agents);
    }
}
