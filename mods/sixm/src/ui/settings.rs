//! The settings, in categories listed down the left: General (your name,
//! the interface, joining, the game mode and updates), Players (on a
//! server: who is on it and talking, their ping, muting them, their IDs in
//! chat), Voice chat,
//! and Keybinds (what each key and pad button does). A key is chosen by clicking its binding and pressing the key; a
//! pad button from a list. Changes are saved at once (`keys`, `voice`).

use std::ops::RangeInclusive;
use std::path::Path;

use larp_mod_api::Mod;
use sixm_egui::egui::{self, RichText};

use super::browser::{self, DIM, GOOD, LIME, RED, WARN, panel, region};
use super::store;
use crate::keys::Setting;
use crate::microphones::{Microphone, matching};
use crate::voice::{LEVEL_STEP, MIC_LEVELS, OUTPUT_LEVELS, Preferences};

/// What `menu` knows this frame.
pub struct View<'a> {
    pub rows: &'a [Setting],
    pub pads: &'a [(u32, String)],
    /// The last change's answer: what moved, or why it could not be made.
    pub note: Option<(&'a str, bool)>,
    /// The pad this frame: back, and the category turned to (-1, 0, 1).
    pub back: bool,
    pub tab: i32,
    /// The pad this frame: focus to the next (1) or previous (-1) control,
    /// press the one that has it; and whether an accept (the pad's, Enter
    /// or Space) is still held down.
    pub step: i32,
    pub accept: bool,
    pub accept_held: bool,
    /// The pad buttons that turn categories, as shown; empty if none.
    pub tab_buttons: &'a str,
    /// The category shown first: Keybinds when opened for the keys
    /// (`rebinds`), or the one the page's Settings handed over to.
    pub first: Option<Category>,
    /// The action waiting for a press on a wheel or joystick.
    pub wheel_waiting: Option<&'static str>,
    pub voice: Voice,
    pub general: General<'a>,
    /// Everyone on the server joined, this player first; none off a server.
    pub players: Option<&'a [Player]>,
    /// Text chat shows each player's ID by their name.
    pub chat_ids: bool,
    /// Text chat has its swearing starred out.
    pub chat_filter: bool,
}

/// General's settings as they are now.
pub struct General<'a> {
    /// The name other players see.
    pub name: &'a str,
    /// The last server is joined when the game starts.
    pub autojoin: bool,
    pub discord: Option<bool>,
    /// A server with its own Discord application may show it (off by default).
    pub discord_servers: Option<bool>,
    /// FasterMP updates itself; the build running, and what the updater said.
    pub updates: bool,
    pub build: u32,
    pub update_note: &'a str,
    /// Other players' names are drawn over their heads.
    pub nameplates: bool,
    /// How far away, in metres.
    pub nameplate_range: u32,
    /// Nude characters are dressed on this screen.
    pub hide_nudity: bool,
    /// Other players may ask this one for a gesture (hold hands, kiss).
    pub gesture_asks: bool,
    /// The game is in story mode; a switch is under way.
    pub story: bool,
    pub switching: bool,
}

/// Someone on the server joined, for the Players list.
#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    /// The server's number for them; 0 while not known yet (servers start at 1).
    pub id: u32,
    pub name: String,
    /// This player.
    pub me: bool,
    /// Their ping in milliseconds, once measured.
    pub ping: Option<u32>,
    /// Heard talking a moment ago.
    pub talking: bool,
    pub muted: bool,
    /// Their Fluxer profile's page, where the server passed their account on
    /// (one that requires Fluxer): their name opens it.
    pub fluxer: Option<String>,
}

/// The settings' categories, in the order listed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Category {
    #[default]
    General,
    Players,
    Voice,
    Keybinds,
    Wheel,
}

/// The categories listed: Players only on a server.
fn categories(on_server: bool) -> Vec<Category> {
    [
        Category::General,
        Category::Players,
        Category::Voice,
        Category::Keybinds,
        Category::Wheel,
    ]
    .into_iter()
    .filter(|&c| on_server || c != Category::Players)
    .collect()
}

impl Category {
    fn title(self) -> &'static str {
        match self {
            Category::General => "General",
            Category::Players => "Players",
            Category::Voice => "Voice chat",
            Category::Keybinds => "Keybinds",
            Category::Wheel => "Wheel setup",
        }
    }

    fn about(self) -> &'static str {
        match self {
            Category::General => "Your name, how FasterMP looks, joining, game mode and updates.",
            Category::Players => {
                "Everyone on this server: who is talking, their ping, muting them, and their IDs in chat."
            }
            Category::Voice => "Talking to players near you on servers that run voice chat.",
            Category::Wheel => "Preview controllers and calibrate separate pedals.",
            Category::Keybinds => {
                "The keys and controller buttons for FasterMP's shortcuts and menus."
            }
        }
    }
}

/// Voice chat's settings as they are now.
pub struct Voice {
    pub now: Preferences,
    pub defaults: Preferences,
    /// Whether the server joined runs voice chat.
    pub running: bool,
    /// The microphone chosen (none: Windows' default), and those connected
    /// (none: not looked up yet).
    pub microphone: Option<Microphone>,
    pub microphones: Option<Vec<Microphone>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Bind the action with this id to the key or button `value`.
    Set {
        id: &'static str,
        pad: bool,
        value: u32,
    },
    /// Every binding back to its default.
    Reset,
    /// Wait for a press on a wheel or joystick for the action with this id.
    WheelListen(&'static str),
    /// Stop waiting, keeping what it had.
    WheelStop,
    /// No wheel input for the action with this id.
    WheelClear(&'static str),
    /// Voice chat's settings changed to these.
    Voice(Preferences),
    /// Talk through this microphone, or Windows' default.
    Microphone(Option<Microphone>),
    /// The name prompt, to change the name.
    Rename,
    /// The last server joined at start, or not.
    Autojoin(bool),
    Discord(bool),
    DiscordServers(bool),
    /// FasterMP updates itself, or not.
    Updates(bool),
    /// Look for an update now.
    CheckUpdates,
    /// Other players' names shown, or not.
    Nameplates(bool),
    /// How far away other players' names show, in metres.
    NameplateRange(u32),
    /// Players' IDs shown by their names in text chat, or not.
    ChatIds(bool),
    /// Nude characters dressed on this screen, or shown as they are.
    HideNudity(bool),
    /// Swearing starred out of text chat, or not.
    ChatFilter(bool),
    /// Other players may ask for gestures, or their asks are declined.
    GestureAsks(bool),
    /// Switch to story mode (`true`) or online: the last save loads.
    Mode { story: bool },
    /// Stop hearing player `id` (`mute`), or hear them again.
    Mute { id: u32, mute: bool },
    /// Open a player's Fluxer profile (this page) in the browser.
    FluxerProfile(String),
    /// Back to the server browser.
    Back,
}

#[derive(Default)]
pub struct State {
    wheel: crate::rig::setup::Setup,
    /// The action waiting for a key, and when the wait began.
    waiting: Option<(&'static str, f64)>,
    /// The last key pressed for it cannot be used: it waits for another.
    refused: bool,
    /// Asked to be sure before resetting everything.
    confirm_reset: bool,
    /// The game mode chosen, asked to be sure before switching to it.
    mode_asked: Option<bool>,
    /// The accept that chose it was let go since: only a new one says yes.
    mode_armed: bool,
    /// Voice levels while a slider is being dragged: saved once let go.
    voice: Option<Preferences>,
    /// The name range while its slider is being dragged: saved once let go.
    nameplate_range: Option<u32>,
    /// The category shown.
    category: Category,
    /// Shown since it was last closed.
    opened: bool,
}

/// A level slider; whether it moved, and whether the change is done (let
/// go, or made with a click or a key).
fn level(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut u16,
    levels: RangeInclusive<u16>,
    on: bool,
) -> (bool, bool) {
    ui.horizontal(|ui| {
        ui.add_sized([110.0, 18.0], egui::Label::new(label));
        let slider = egui::Slider::new(value, levels)
            .step_by(f64::from(LEVEL_STEP))
            .suffix("%");
        let r = ui.add_enabled(on, slider);
        (r.changed(), r.drag_stopped() || r.changed() && !r.dragged())
    })
    .inner
}

const DEFAULT_MICROPHONE: &str = "Windows' default";

/// The microphone to talk through, from those connected.
fn microphones(ui: &mut egui::Ui, voice: &Voice, on: bool, actions: &mut Vec<Action>) {
    let chosen = voice.microphone.as_ref();
    let found = voice.microphones.as_deref().unwrap_or_default();
    let at = chosen.and_then(|c| matching(c, found));
    let shown = match (chosen, at) {
        (None, _) => DEFAULT_MICROPHONE,
        (Some(_), Some(i)) => &found[i].name,
        (Some(c), None) => &c.name,
    };
    ui.horizontal(|ui| {
        ui.add_sized([110.0, 18.0], egui::Label::new("Input device"));
        ui.add_enabled_ui(on, |ui| {
            egui::ComboBox::from_id_salt("microphone")
                .width(360.0)
                .truncate()
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    if ui.selectable_label(chosen.is_none(), DEFAULT_MICROPHONE).clicked() && chosen.is_some() {
                        actions.push(Action::Microphone(None));
                    }
                    for (i, m) in found.iter().enumerate() {
                        if ui.selectable_label(at == Some(i), &m.name).clicked() && at != Some(i) {
                            actions.push(Action::Microphone(Some(m.clone())));
                        }
                    }
                });
        });
    });
    // Nothing is said before the first look.
    if voice.microphones.is_some() {
        let said = if found.is_empty() {
            "No microphone is connected, or Windows doesn't let apps use it."
        } else if chosen.is_some() && at.is_none() {
            "It isn't connected: Windows' default is used until it's back."
        } else {
            return;
        };
        ui.label(RichText::new(said).small().color(WARN));
    }
}

/// Mouse buttons and Escape never become a binding from a press here:
/// Escape stops the choice, and the mouse is what clicked.
const NOT_CHOSEN: [u32; 3] = [0x01, 0x02, 0x1B];

/// The first key pressed since the last frame, for the action waiting
/// (`id`), or the mouse button held where it can have one.
pub fn pressed_key(m: &Mod, id: &str) -> Option<u32> {
    if m.key_pressed(0x1B) {
        return Some(0x1B);
    }
    if let Some(button) = crate::keys::mouse_held(id) {
        return Some(button);
    }
    (0x03..=0xFE)
        .filter(|k| !NOT_CHOSEN.contains(k))
        // Shift, Ctrl and Alt of either side, as some runners report them
        // beside the left or right one: that one is meant.
        .filter(|k| !(0x10..=0x12).contains(k))
        .filter(|&k| m.key_pressed(k))
        // The key under Esc is Backtick on any layout.
        .find_map(crate::keys::from_layout)
}

impl State {
    /// The action waiting for a key.
    pub fn waiting(&self) -> Option<&'static str> {
        self.waiting.map(|(id, _)| id)
    }

    pub(super) fn load(dir: &Path) -> Self {
        Self { wheel: crate::rig::setup::Setup::load_settings(dir), ..Self::default() }
    }

    pub(super) fn unload(&mut self) {
        self.wheel.unload();
    }

    pub fn cancel(&mut self) {
        self.wheel.close();
        self.waiting = None;
        self.refused = false;
        self.confirm_reset = false;
        self.mode_asked = None;
        self.voice = None;
        self.nameplate_range = None;
        self.opened = false;
    }

    /// The category shown.
    #[cfg(test)]
    fn category(&self) -> Category {
        self.category
    }

    /// Shows `to`; a key choice or reset asked for elsewhere is left.
    fn turn_to(&mut self, to: Category) {
        if to != self.category {
            self.wheel.close();
            self.category = to;
            self.waiting = None;
            self.refused = false;
            self.confirm_reset = false;
            self.mode_asked = None;
        }
    }

    /// Your name, the interface, joining, the game mode and updates.
    fn general(
        &mut self,
        ui: &mut egui::Ui,
        g: &General,
        accept_held: bool,
        sizes: &mut browser::State,
        dir: &Path,
        actions: &mut Vec<Action>,
    ) {
        if !accept_held {
            self.mode_armed = true;
        }
        group(ui, "Player", true);
        ui.horizontal(|ui| {
            let name = if g.name.is_empty() {
                "No name yet"
            } else {
                g.name
            };
            ui.label(RichText::new(name).size(16.0));
            if ui.button("Change name").clicked() {
                actions.push(Action::Rename);
            }
        });
        hint(ui, "The name other players see.");

        group(ui, "Interface", false);
        ui.horizontal(|ui| {
            ui.label("Size");
            let mut size = sizes.size();
            for choice in store::SIZES {
                ui.selectable_value(&mut size, choice, format!("{choice}%"));
            }
            if size != sizes.size() {
                sizes.set_size(dir, size);
            }
        });
        hint(ui, "Also Ctrl and + or - while a menu is open.");
        let mut names = g.nameplates;
        if ui
            .checkbox(&mut names, "Show other players' names")
            .changed()
        {
            actions.push(Action::Nameplates(names));
        }
        let mut range = self.nameplate_range.unwrap_or(g.nameplate_range);
        let (moved, done) = ui
            .horizontal(|ui| {
                ui.add_sized([110.0, 18.0], egui::Label::new("Name distance"));
                let slider = egui::Slider::new(&mut range, crate::nameplates::RANGES)
                    .step_by(f64::from(crate::nameplates::RANGE_STEP))
                    .suffix(" m");
                let r = ui.add_enabled(g.nameplates, slider);
                (r.changed(), r.drag_stopped() || r.changed() && !r.dragged())
            })
            .inner;
        if done {
            self.nameplate_range = None;
            if range != g.nameplate_range {
                actions.push(Action::NameplateRange(range));
            }
        } else if moved {
            self.nameplate_range = Some(range);
        }
        hint(
            ui,
            &format!(
                "The names over other players' heads, and how far away they show (default {} m).",
                crate::nameplates::DEFAULT_RANGE
            ),
        );
        let mut hidden = g.hide_nudity;
        if ui.checkbox(&mut hidden, "Hide nudity").changed() {
            actions.push(Action::HideNudity(hidden));
        }
        ui.horizontal_wrapped(|ui| {
            hint(
                ui,
                "Nude players and characters wear a t-shirt and shorts or pants, and keep their own skin, face and hair. Only on your screen.",
            );
            ui.label(RichText::new("- Experimental").small().strong().color(LIME));
        });

        group(ui, "Online", false);
        if let Some(mut on) = g.discord && ui.checkbox(&mut on, "Show FasterMP on Discord").changed() {
            actions.push(Action::Discord(on));
        }
        if let Some(mut on) = g.discord_servers
            && ui.checkbox(&mut on, "Let servers show their own status on Discord").changed()
        {
            actions.push(Action::DiscordServers(on));
        }
        if g.discord_servers.is_some() {
            hint(ui, "A server with its own Discord application then shows its name and whatever its scripts choose.");
        }
        let mut join = g.autojoin;
        if ui
            .checkbox(&mut join, "Join the last server when the game starts")
            .changed()
        {
            actions.push(Action::Autojoin(join));
        }
        hint(
            ui,
            "Once your world is up, FasterMP goes back to the server you were in last. Not in story mode: that starts on your own.",
        );

        let mut asks = g.gesture_asks;
        if ui
            .checkbox(&mut asks, "Let players ask me for gestures")
            .changed()
        {
            actions.push(Action::GestureAsks(asks));
        }
        hint(
            ui,
            "Players nearby can ask you to hold hands or kiss. Off: their asks are declined without asking you.",
        );

        group(ui, "Game mode", false);
        let shown = self.mode_asked.unwrap_or(g.story);
        let mut story = shown;
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!g.switching, |ui| {
                ui.selectable_value(&mut story, false, "Online");
                ui.selectable_value(&mut story, true, "Story mode");
            });
            if g.switching {
                ui.label(RichText::new("Switching...").color(LIME));
            }
        });
        if story != shown {
            self.mode_asked = (story != g.story).then_some(story);
            // The Enter or pad press that chose it may still be down: Yes
            // waits for it to be let go, so it never says yes by itself.
            self.mode_armed = false;
        }
        match self.mode_asked {
            Some(story) if !g.switching => {
                ui.horizontal(|ui| {
                    ui.colored_label(
                        WARN,
                        "Switching reloads your last save and leaves the server. Switch now?",
                    );
                    let yes = egui::Button::new("Yes, switch");
                    if ui.add_enabled(self.mode_armed, yes).clicked() {
                        self.mode_asked = None;
                        actions.push(Action::Mode { story });
                    }
                    if ui.button("No").clicked() {
                        self.mode_asked = None;
                    }
                });
            }
            _ => hint(
                ui,
                "Online is for playing on servers. Story mode plays the game's story on your own; you can still join a story server to play it alongside friends. The game starts in the mode chosen here.",
            ),
        }

        group(ui, "Updates", false);
        let mut updates = g.updates;
        if ui
            .checkbox(&mut updates, "Update FasterMP automatically")
            .changed()
        {
            actions.push(Action::Updates(updates));
        }
        ui.horizontal(|ui| {
            match crate::update::test_label() {
                Some(test) => ui.label(RichText::new(format!("{test} · on build {}", g.build)).color(egui::Color32::from_rgb(255, 196, 0))),
                None => ui.label(RichText::new(format!("Build {}", g.build)).color(DIM)),
            };
            if ui
                .add_enabled(g.updates, egui::Button::new("Check for updates"))
                .clicked()
            {
                actions.push(Action::CheckUpdates);
            }
        });
        if !g.update_note.is_empty() {
            hint(ui, g.update_note);
        }
    }

    /// Voice chat: on or off, noise suppression, the microphone used, and
    /// its and the headphones' levels.
    fn voice(
        &mut self,
        ui: &mut egui::Ui,
        voice: &Voice,
        talk: Option<&str>,
        actions: &mut Vec<Action>,
    ) {
        let mut p = self.voice.unwrap_or(voice.now);
        p.hot_mic = voice.now.hot_mic; // Never restore an old toggle from a slider drag.
        let (mut moved, mut done) = (false, false);
        ui.horizontal(|ui| {
            done |= ui.checkbox(&mut p.enabled, "Voice chat on").changed();
            done |= ui
                .add_enabled(
                    p.enabled,
                    egui::Checkbox::new(&mut p.noise_suppression, "Noise suppression"),
                )
                .on_hover_text("Quietens fans, keyboards and other noise around you")
                .changed();
            if p != voice.defaults && ui.small_button("Defaults").clicked() {
                p = voice.defaults;
                done = true;
            }
        });
        done |= ui.add_enabled(p.enabled,
            egui::Checkbox::new(&mut p.hot_mic, "Hot mic (talk without a key)")).changed();
        done |= ui
            .add_enabled(p.enabled, egui::Checkbox::new(&mut p.effects, "Radio and phone sound"))
            .on_hover_text("Voices heard over a radio or a phone call sound like one. Off: every voice sounds plain")
            .changed();
        microphones(ui, voice, p.enabled, actions);
        for (label, value, levels) in [
            ("Microphone", &mut p.mic, MIC_LEVELS),
            ("Headphones", &mut p.output, OUTPUT_LEVELS),
        ] {
            let (m, d) = level(ui, label, value, levels, p.enabled);
            (moved, done) = (moved || m, done || d);
        }
        let said = match (voice.running, talk) {
            _ if p.enabled && p.hot_mic =>
                "Hot mic is on: players near you hear you when you speak.".to_owned(),
            (false, _) => {
                "This server has no voice chat. These settings are kept for servers that do."
                    .to_owned()
            }
            (true, Some(key)) if !key.is_empty() => {
                format!("Hold {key} to talk. Its key is under Keybinds.")
            }
            (true, _) => "Push to talk has no key: give it one under Keybinds.".to_owned(),
        };
        ui.label(RichText::new(said).small().color(DIM));
        if done {
            self.voice = None;
            if p != voice.now {
                actions.push(Action::Voice(p));
            }
        } else if moved {
            self.voice = Some(p);
        }
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        sizes: &mut browser::State,
        dir: &Path,
        pressed: Option<u32>,
        actions: &mut Vec<Action>,
    ) {
        let now = ui.input(|i| i.time);
        // The key pressed goes to the action waiting; Escape stops waiting.
        if let Some((id, since)) = self.waiting
            && let Some(key) = pressed
            && now - since > 0.15
        {
            // One it cannot have is said so, and the wait goes on: ending
            // it there looked as if the key was not heard.
            self.refused = key != 0x1B && !crate::keys::takes(id, key);
            if !self.refused {
                self.waiting = None;
            }
            if key != 0x1B && !self.refused {
                actions.push(Action::Set {
                    id,
                    pad: false,
                    value: key,
                });
            }
        } else if self.waiting.is_none()
            && (view.back || ui.input(|i| i.key_pressed(egui::Key::Escape)))
        {
            actions.push(if view.wheel_waiting.is_some() { Action::WheelStop } else { Action::Back });
        }
        // A controller moves the focus with up and down and presses what
        // has it with accept, as Tab and Enter do. egui may lay a frame out
        // twice: once.
        if self.waiting.is_none() && ui.ctx().current_pass_index() == 0 {
            if view.step != 0 {
                let way = if view.step > 0 {
                    egui::FocusDirection::Next
                } else {
                    egui::FocusDirection::Previous
                };
                ui.ctx().memory_mut(|m| m.move_focus(way));
            }
            if view.accept {
                ui.ctx().input_mut(|i| {
                    i.events.push(egui::Event::Key {
                        key: egui::Key::Enter,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::default(),
                    })
                });
            }
        }

        if !self.opened {
            self.opened = true;
            if let Some(first) = view.first {
                self.turn_to(first);
            }
        }
        let listed = categories(view.players.is_some());
        // Left the server: its players go, and General shows.
        if !listed.contains(&self.category) {
            self.turn_to(Category::General);
        }
        // egui may lay a frame out twice: the press turns once.
        if view.tab != 0 && self.waiting.is_none() && ui.ctx().current_pass_index() == 0 {
            let at = listed.iter().position(|&c| c == self.category).unwrap_or(0) as i32;
            let to = listed[(at + view.tab).rem_euclid(listed.len() as i32) as usize];
            self.turn_to(to);
        }

        let panel = panel(ui);
        region(ui, panel.shrink(20.0), |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("FasterMP").heading().color(LIME));
                ui.label(RichText::new("settings").heading());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Back").clicked() {
                        actions.push(Action::Back);
                    }
                });
            });
            ui.separator();

            let foot = 44.0;
            let height = ui.available_height() - foot;
            let width = ui.available_width();
            ui.allocate_ui_with_layout(
                egui::vec2(width, height),
                egui::Layout::left_to_right(egui::Align::Min),
                |ui| {
                    ui.set_height(height);
                    // The categories, down the left.
                    ui.allocate_ui_with_layout(
                        egui::vec2(170.0, height),
                        egui::Layout::top_down_justified(egui::Align::LEFT),
                        |ui| {
                            ui.set_max_height(height);
                            ui.add_space(4.0);
                            for &category in &listed {
                                let text = RichText::new(category.title()).size(16.0);
                                let shown = self.category == category;
                                let item = egui::Button::selectable(shown, text)
                                    .min_size(egui::vec2(170.0, 32.0));
                                if ui.add(item).clicked() {
                                    self.turn_to(category);
                                }
                            }
                            if !view.tab_buttons.is_empty() {
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new(format!("{}: categories", view.tab_buttons))
                                        .small()
                                        .color(DIM),
                                );
                            }
                        },
                    );
                    ui.separator();
                    // The category shown.
                    ui.vertical(|ui| {
                        ui.set_max_height(height);
                        ui.label(
                            RichText::new(self.category.title())
                                .strong()
                                .size(18.0)
                                .color(LIME),
                        );
                        ui.label(RichText::new(self.category.about()).small().color(DIM));
                        ui.add_space(8.0);
                        egui::ScrollArea::vertical()
                            .id_salt(("settings", self.category.title()))
                            .max_height(ui.available_height())
                            .auto_shrink([false, false])
                            .show(ui, |ui| match self.category {
                                Category::General => self.general(
                                    ui,
                                    &view.general,
                                    view.accept_held,
                                    sizes,
                                    dir,
                                    actions,
                                ),
                                Category::Players => players(
                                    ui,
                                    view.players.unwrap_or_default(),
                                    view.voice.running,
                                    view.chat_ids,
                                    view.chat_filter,
                                    actions,
                                ),
                                Category::Voice => {
                                    let talk = view
                                        .rows
                                        .iter()
                                        .find(|r| r.id == "talk")
                                        .map(|r| r.key.as_str());
                                    self.voice(ui, &view.voice, talk, actions);
                                }
                                Category::Wheel => self.wheel.show(ui, dir),
                                Category::Keybinds => self.keybinds(ui, view, now, actions),
                            });
                    });
                },
            );

            ui.separator();
            ui.horizontal(|ui| {
                if self.confirm_reset {
                    ui.colored_label(WARN, "Put every key and button back as it was at first?");
                    if ui.button("Yes, reset").clicked() {
                        self.confirm_reset = false;
                        actions.push(Action::Reset);
                    }
                    if ui.button("No").clicked() {
                        self.confirm_reset = false;
                    }
                } else {
                    if self.category == Category::Keybinds
                        && ui.button("Reset keybinds to defaults").clicked()
                    {
                        self.confirm_reset = true;
                    }
                    if self.waiting.is_some() && self.refused {
                        ui.colored_label(
                            RED,
                            "That key can't be used for this. Press another, or Escape to keep the one it has.",
                        );
                    } else if self.waiting.is_some() {
                        ui.colored_label(
                            LIME,
                            "Press the key to use, or Escape to keep the one it has.",
                        );
                    } else if view.wheel_waiting.is_some() {
                        ui.colored_label(
                            LIME,
                            "Press a button or a hat, or push a stick, on the wheel or joystick. Escape keeps the one it has.",
                        );
                    } else if let Some((note, ok)) = view.note {
                        ui.colored_label(if ok { GOOD } else { RED }, note);
                    } else {
                        ui.label(
                            RichText::new("Click a key or a setting to change it. Changes are saved at once.")
                                .color(DIM),
                        );
                    }
                }
            });
        });
    }

    /// Shortcuts, then the controls used inside the menus.
    fn keybinds(&mut self, ui: &mut egui::Ui, view: &View, now: f64, actions: &mut Vec<Action>) {
        for (title, menu_control) in [("Shortcuts", false), ("Menu controls", true)] {
            ui.label(RichText::new(title).strong());
            ui.label(
                RichText::new(if menu_control {
                    "Used inside FasterMP's menus. They may share a key with a shortcut."
                } else {
                    "Work anywhere in the game."
                })
                .small()
                .color(DIM),
            );
            ui.add_space(2.0);
            egui::Grid::new(title)
                .num_columns(5)
                .spacing([18.0, 6.0])
                .min_col_width(80.0)
                .striped(true)
                .show(ui, |ui| {
                    ui.label(RichText::new("Action").color(DIM));
                    ui.label(RichText::new("Keyboard").color(DIM));
                    ui.label(RichText::new("Controller").color(DIM));
                    ui.label(RichText::new("Wheel or joystick").color(DIM));
                    ui.label("");
                    ui.end_row();
                    for row in view.rows.iter().filter(|r| r.menu_control == menu_control) {
                        self.row(ui, row, view.pads, view.wheel_waiting, now, actions);
                        ui.end_row();
                    }
                });
            ui.add_space(14.0);
        }
    }

    fn row(
        &mut self,
        ui: &mut egui::Ui,
        row: &Setting,
        pads: &[(u32, String)],
        wheel_waiting: Option<&str>,
        now: f64,
        actions: &mut Vec<Action>,
    ) {
        ui.label(&row.label.to_string());
        let waiting = self.waiting() == Some(row.id);
        let text = if waiting && self.refused {
            RichText::new("Not that key...").color(RED)
        } else if waiting {
            RichText::new("Press a key...").color(LIME)
        } else {
            RichText::new(&row.key)
        };
        let button = ui.add(
            egui::Button::new(text)
                .min_size(egui::vec2(150.0, 0.0))
                .selected(waiting),
        );
        if button.clicked() {
            self.waiting = if waiting { None } else { Some((row.id, now)) };
            self.refused = false;
        }
        let mut pad = row.pad;
        egui::ComboBox::from_id_salt(("pad", row.id))
            .width(150.0)
            .selected_text(&row.pad_name)
            .show_ui(ui, |ui| {
                for (bits, name) in pads {
                    ui.selectable_value(&mut pad, *bits, name);
                }
            });
        if pad != row.pad {
            actions.push(Action::Set {
                id: row.id,
                pad: true,
                value: pad,
            });
        }
        let listening = wheel_waiting == Some(row.id);
        ui.horizontal(|ui| {
            let text = if listening {
                RichText::new("Press it on the wheel...").color(LIME)
            } else {
                RichText::new(&row.wheel)
            };
            let button = ui
                .add(egui::Button::new(text).min_size(egui::vec2(150.0, 0.0)).selected(listening))
                .on_hover_text("Click, then press a button or a hat, or push a stick, on your wheel or joystick");
            if button.clicked() {
                self.waiting = None;
                actions.push(if listening { Action::WheelStop } else { Action::WheelListen(row.id) });
            }
            if row.wheel != "None"
                && ui.small_button("x").on_hover_text("No wheel or joystick input for this").clicked()
            {
                actions.push(Action::WheelClear(row.id));
            }
        });
        ui.horizontal(|ui| {
            if !row.default {
                ui.label(RichText::new("changed").small().color(DIM));
            }
            if ui
                .small_button("Unbind")
                .on_hover_text("No key for this (some actions need one)")
                .clicked()
            {
                self.waiting = None;
                actions.push(Action::Set {
                    id: row.id,
                    pad: false,
                    value: 0,
                });
            }
        });
    }
}

/// A group's title within a category.
fn group(ui: &mut egui::Ui, title: &str, first: bool) {
    if !first {
        ui.add_space(14.0);
    }
    ui.label(RichText::new(title).strong());
    ui.add_space(2.0);
}

/// A line saying what a setting does.
fn hint(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).small().color(DIM));
}

/// The colour a ping shows in: good, so-so, or bad.
fn ping_colour(ms: u32) -> egui::Color32 {
    match ms {
        0..80 => GOOD,
        80..150 => WARN,
        _ => RED,
    }
}

/// A player's ID as the list shows it: `#7`; none while not known yet.
fn shown_id(id: u32) -> Option<String> {
    (id != 0).then(|| format!("#{id}"))
}

/// Everyone on the server: their ID by their name (as `/tp` and `voice
/// mute` take it), a dot lit while they talk, their ping, and a button to
/// mute them (or hear them again). Then whether chat shows those IDs, and
/// whether it stars out swearing.
fn players(
    ui: &mut egui::Ui,
    list: &[Player],
    voice: bool,
    chat_ids: bool,
    chat_filter: bool,
    actions: &mut Vec<Action>,
) {
    let count = match list.len() {
        1 => "Only you are on this server.".to_owned(),
        n => format!("{n} players on this server."),
    };
    hint(ui, &count);
    if !voice {
        hint(
            ui,
            "This server has no voice chat: nobody can be heard or muted.",
        );
    }
    if list.iter().any(|p| !p.me && p.fluxer.is_some()) {
        hint(ui, "Click a name to open their Fluxer profile.");
    }
    ui.add_space(6.0);
    egui::Grid::new("players")
        .num_columns(4)
        .spacing([18.0, 10.0])
        .striped(true)
        .show(ui, |ui| {
            for title in ["Player", "Voice", "Ping", ""] {
                ui.label(RichText::new(title).small().color(DIM));
            }
            ui.end_row();
            for p in list {
                ui.horizontal(|ui| {
                    match p.fluxer.as_ref().filter(|_| !p.me) {
                        Some(page) => {
                            let name = ui
                                .link(RichText::new(&p.name).size(15.0))
                                .on_hover_text("Open their Fluxer profile");
                            if name.clicked() {
                                actions.push(Action::FluxerProfile(page.clone()));
                            }
                        }
                        None => {
                            ui.label(RichText::new(&p.name).size(15.0));
                        }
                    }
                    if let Some(id) = shown_id(p.id) {
                        ui.label(RichText::new(id).monospace().color(DIM));
                    }
                    if p.me {
                        ui.label(RichText::new("(you)").color(DIM));
                    }
                });
                ui.horizontal(|ui| {
                    let (dot, _) =
                        ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                    let lit = p.talking && !p.muted;
                    let colour = if lit { GOOD } else { DIM.gamma_multiply(0.5) };
                    ui.painter().circle_filled(dot.center(), 4.5, colour);
                    let (said, colour) = match (p.muted, p.talking) {
                        (true, _) => ("Muted", RED),
                        (false, true) => ("Speaking", GOOD),
                        (false, false) => ("Quiet", DIM),
                    };
                    ui.label(RichText::new(said).color(colour));
                });
                match p.ping {
                    Some(ms) => ui.label(RichText::new(format!("{ms} ms")).color(ping_colour(ms))),
                    None => ui.label(RichText::new("...").color(DIM)),
                };
                if p.me {
                    ui.label("");
                } else {
                    let text = if p.muted { "Unmute" } else { "Mute" };
                    let button = egui::Button::new(text).min_size(egui::vec2(80.0, 0.0));
                    if ui.add_enabled(voice, button).clicked() {
                        actions.push(Action::Mute {
                            id: p.id,
                            mute: !p.muted,
                        });
                    }
                }
                ui.end_row();
            }
        });

    group(ui, "Text chat", false);
    let mut ids = chat_ids;
    if ui.checkbox(&mut ids, "Show player IDs in chat").changed() {
        actions.push(Action::ChatIds(ids));
    }
    hint(
        ui,
        "Each name in chat gets the player's ID, as in Ann #5: hello. It is the ID /tp and /w take.",
    );
    let mut filter = chat_filter;
    if ui.checkbox(&mut filter, "Filter swear words in chat").changed() {
        actions.push(Action::ChatFilter(filter));
    }
    hint(
        ui,
        "Swearing shows as f***, and slurs as stars. Only on your screen: others see what was typed.",
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &'static str, key: &str) -> Setting {
        Setting { id, label: "An action", menu_control: false, key: key.into(), pad: 0, pad_name: "Unbound".into(), wheel: "None".into(), default: true }
    }

    /// The page as `ui::settings` runs it: frame by frame, with a click at
    /// `click` or a key pressed.
    struct Page {
        context: egui::Context,
        state: State,
        sizes: browser::State,
        time: f64,
        /// The voice settings saved, as `menu` hands them back.
        voice: Option<Preferences>,
        /// The microphone chosen, and those connected.
        microphone: Option<Microphone>,
        microphones: Vec<Microphone>,
        /// The pad's category turn next frame, and opened for the keys.
        tab: i32,
        keys_first: bool,
        /// General's settings as `menu` hands them back.
        updates: bool,
        story: bool,
        /// The pad next frame: a step, an accept, and whether one is held.
        step: i32,
        accept: bool,
        accept_held: bool,
        /// The server's players, on one.
        players: Option<Vec<Player>>,
        /// Chat shows players' IDs, as `menu` hands it back.
        chat_ids: bool,
        chat_filter: bool,
        gesture_asks: bool,
    }

    impl Page {
        fn new() -> Page {
            let context = egui::Context::default();
            Page {
                context,
                state: State::default(),
                sizes: browser::State::default(),
                time: 1.0,
                voice: None,
                microphone: None,
                microphones: ["Headset", "Webcam"].map(|n| Microphone { id: n.to_lowercase(), name: n.into() }).into(),
                tab: 0,
                keys_first: false,
                updates: true,
                story: false,
                step: 0,
                accept: false,
                accept_held: false,
                players: None,
                chat_ids: false,
                chat_filter: false,
                gesture_asks: true,
            }
        }

        /// A click on the text `text`; what the page asked for.
        fn click(&mut self, text: &str) -> Vec<Action> {
            let (_, out) = self.frame(vec![], None, 0.02);
            let at = out
                .shapes
                .iter()
                .find_map(|s| find_text(&s.shape, text))
                .expect(text);
            let press = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            self.frame(vec![egui::Event::PointerMoved(at)], None, 0.02);
            self.frame(vec![press(true)], None, 0.02);
            self.frame(vec![press(false)], None, 0.06).0
        }

        fn frame(&mut self, events: Vec<egui::Event>, pressed: Option<u32>, step: f64) -> (Vec<Action>, egui::FullOutput) {
            self.time += step;
            let rows: Vec<Setting> = ["menu", "console", "ride", "spawn", "chat", "command_chat", "roster", "talk", "up", "down", "left", "right", "accept", "back", "secondary", "tertiary", "page_up", "page_down", "hotmic"]
                .into_iter().enumerate().map(|(i, id)| { let mut r = row(id, if id == "chat" { "T" } else { "Some key" }); r.menu_control = (8..18).contains(&i); r }).collect();
            let pads = crate::keys::pad_choices();
            let on = Preferences { enabled: true, hot_mic: false, noise_suppression: true, mic: 100, output: 100, effects: true };
            let voice = Voice { now: self.voice.unwrap_or(on), defaults: on, running: true, microphone: self.microphone.clone(), microphones: Some(self.microphones.clone()) };
            let general = General { discord: None, discord_servers: None, name: "Player", autojoin: true, updates: self.updates, build: 184, update_note: "", nameplates: true, nameplate_range: crate::nameplates::DEFAULT_RANGE, gesture_asks: self.gesture_asks, hide_nudity: false, story: self.story, switching: false };
            let view = View { rows: &rows, pads: &pads, note: None, wheel_waiting: None, back: false, tab: std::mem::take(&mut self.tab), tab_buttons: "LB / RB", first: self.keys_first.then_some(Category::Keybinds), voice, general, step: std::mem::take(&mut self.step), accept: std::mem::take(&mut self.accept), accept_held: self.accept_held, players: self.players.as_deref(), chat_ids: self.chat_ids, chat_filter: self.chat_filter };
            let mut actions = Vec::new();
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1920.0, 1080.0))),
                time: Some(self.time),
                events,
                focused: true,
                ..Default::default()
            };
            let (state, sizes) = (&mut self.state, &mut self.sizes);
            let mut output = self.context.clone().run_ui(raw, |ui| {
                actions.clear();
                state.show(ui, &view, sizes, Path::new("."), pressed, &mut actions);
            });
            // Nothing is painted here, and egui minds textures dropped unseen.
            output.textures_delta.clear();
            (actions, output)
        }
    }

    fn find_text(shape: &egui::Shape, text: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == text => Some(t.pos + t.galley.size() / 2.0),
            egui::Shape::Vec(v) => v.iter().find_map(|s| find_text(s, text)),
            _ => None,
        }
    }

    #[test]
    fn a_key_pressed_after_clicking_its_button_is_bound() {
        let mut page = Page::new();
        for _ in 0..3 {
            page.frame(vec![], None, 0.02);
        }
        page.click("Keybinds");
        assert_eq!(page.state.category(), Category::Keybinds);
        let (_, out) = page.frame(vec![], None, 0.02);
        let at = out.shapes.iter().find_map(|s| find_text(&s.shape, "T")).expect("the chat key's button");
        let press = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        page.frame(vec![egui::Event::PointerMoved(at)], None, 0.02);
        page.frame(vec![press(true)], None, 0.02);
        page.frame(vec![press(false)], None, 0.06);
        assert_eq!(page.state.waiting(), Some("chat"));
        page.frame(vec![], None, 0.5);
        // Shift is none of chat's: said so, and still waiting.
        let (actions, out) = page.frame(vec![], Some(0xA0), 0.02);
        assert_eq!((actions.as_slice(), page.state.waiting()), (&[][..], Some("chat")));
        assert!(out.shapes.iter().any(|s| find_text(&s.shape, "Not that key...").is_some()));
        let (actions, _) = page.frame(vec![], Some(0x59), 0.02);
        assert_eq!(actions, [Action::Set { id: "chat", pad: false, value: 0x59 }]);
    }

    #[test]
    fn voice_chat_is_turned_off_and_back_to_its_defaults_from_the_page() {
        let mut page = Page::new();
        for _ in 0..3 {
            page.frame(vec![], None, 0.02);
        }
        let on = Preferences {
            enabled: true,
            hot_mic: false, noise_suppression: true,
            mic: 100,
            output: 100,
            effects: true,
        };
        let off = Preferences {
            enabled: false,
            ..on
        };
        page.click("Voice chat");
        let label = "Hot mic (talk without a key)";
        assert_eq!(page.click(label), [Action::Voice(Preferences { hot_mic:true, ..on })]);
        assert_eq!(page.click("Voice chat on"), [Action::Voice(off)]);
        page.voice = Some(off);
        assert!(page.click(label).is_empty());
        // Off is not the default: the page offers it back.
        assert_eq!(page.click("Defaults"), [Action::Voice(on)]);
    }

    #[test]
    fn a_microphone_is_chosen_and_a_missing_one_is_said() {
        let mut page = Page::new();
        for _ in 0..3 {
            page.frame(vec![], None, 0.02);
        }
        page.click("Voice chat");
        assert!(page.click(DEFAULT_MICROPHONE).is_empty(), "only opens the list");
        page.frame(vec![], None, 0.02);
        let webcam = page.microphones[1].clone();
        assert_eq!(page.click("Webcam"), [Action::Microphone(Some(webcam.clone()))]);
        let gone = "It isn't connected: Windows' default is used until it's back.";
        let says = |page: &mut Page| {
            let (_, out) = page.frame(vec![], None, 0.02);
            out.shapes.iter().any(|s| find_text(&s.shape, gone).is_some())
        };
        page.microphone = Some(webcam);
        assert!(!says(&mut page));
        // Unplugged: its name stays, and the default is one click away.
        page.microphones.pop();
        assert!(says(&mut page));
        assert!(page.click("Webcam").is_empty());
        page.frame(vec![], None, 0.02);
        assert_eq!(page.click(DEFAULT_MICROPHONE), [Action::Microphone(None)]);
    }

    #[test]
    fn each_category_shows_only_its_own_settings() {
        let mut page = Page::new();
        let texts = |page: &mut Page| {
            let (_, out) = page.frame(vec![], None, 0.02);
            let has = |t: &str| out.shapes.iter().any(|s| find_text(&s.shape, t).is_some());
            (has("Change name"), has("Voice chat on"), has("Shortcuts"))
        };
        for _ in 0..3 {
            page.frame(vec![], None, 0.02);
        }
        assert_eq!(texts(&mut page), (true, false, false), "General first");
        page.click("Voice chat");
        assert_eq!(texts(&mut page), (false, true, false));
        page.click("Keybinds");
        assert_eq!(texts(&mut page), (false, false, true));
        // The reset is the keybinds' own.
        assert!(page.click("Reset keybinds to defaults").is_empty());
        page.click("General");
        assert!(
            !page.state.confirm_reset,
            "the question left with its category"
        );
    }

    #[test]
    fn the_pad_turns_categories_and_rebinds_opens_on_the_keys() {
        let mut page = Page::new();
        page.frame(vec![], None, 0.02);
        for (turn, to) in [
            (1, Category::Voice),
            (1, Category::Keybinds),
            (1, Category::Wheel),
            (1, Category::General),
            (-1, Category::Wheel),
            (-1, Category::Keybinds),
        ] {
            page.tab = turn;
            page.frame(vec![], None, 0.02);
            assert_eq!(page.state.category(), to);
        }
        page.click("General");
        // Closed, and opened again with `rebinds`.
        page.state.cancel();
        page.keys_first = true;
        page.frame(vec![], None, 0.02);
        assert_eq!(page.state.category(), Category::Keybinds);
        // Only as it opens: a click away stays.
        page.click("Voice chat");
        assert_eq!(page.state.category(), Category::Voice);
    }

    #[test]
    fn general_turns_its_settings_on_and_off() {
        let mut page = Page::new();
        for _ in 0..3 {
            page.frame(vec![], None, 0.02);
        }
        assert_eq!(page.click("Change name"), [Action::Rename]);
        assert_eq!(
            page.click("Let players ask me for gestures"),
            [Action::GestureAsks(false)]
        );
        assert_eq!(
            page.click("Show other players' names"),
            [Action::Nameplates(false)]
        );
        assert_eq!(page.click("Hide nudity"), [Action::HideNudity(true)]);
        assert_eq!(
            page.click("Join the last server when the game starts"),
            [Action::Autojoin(false)]
        );
        assert_eq!(
            page.click("Update FasterMP automatically"),
            [Action::Updates(false)]
        );
        assert_eq!(page.click("Check for updates"), [Action::CheckUpdates]);
        // With updates off there is nothing to check.
        page.updates = false;
        assert!(page.click("Check for updates").is_empty());
    }

    #[test]
    fn the_game_mode_switches_only_once_asked() {
        let mut page = Page::new();
        for _ in 0..3 {
            page.frame(vec![], None, 0.02);
        }
        assert!(page.click("Story mode").is_empty(), "not at once");
        assert!(page.click("No").is_empty());
        assert_eq!(page.state.mode_asked, None);
        page.click("Story mode");
        assert_eq!(page.click("Yes, switch"), [Action::Mode { story: true }]);
        // Asked again, then left for another category: the question goes.
        page.click("Story mode");
        page.click("Keybinds");
        assert_eq!(page.state.mode_asked, None);
        // Back to the mode it is in: nothing to ask.
        page.click("General");
        page.story = true;
        assert!(page.click("Story mode").is_empty());
        assert_eq!(page.state.mode_asked, None);
    }

    impl Page {
        /// The text of the control that has the focus, after a frame.
        fn focused(&mut self) -> Option<String> {
            let (_, out) = self.frame(vec![], None, 0.02);
            let id = self.context.memory(|m| m.focused())?;
            let rect = self.context.read_response(id)?.rect;
            let mut texts = Vec::new();
            for shape in &out.shapes {
                in_rect(&shape.shape, rect, &mut texts);
            }
            texts.into_iter().next()
        }

        /// Steps the pad's focus on until `text` has it; whether it got there.
        fn step_to(&mut self, text: &str) -> bool {
            for _ in 0..60 {
                self.step = 1;
                if self.focused().as_deref() == Some(text) {
                    return true;
                }
            }
            false
        }

        /// The pad's accept: pressed, then held a frame, then let go.
        fn accept(&mut self, let_go: bool) -> Vec<Action> {
            self.accept = true;
            self.accept_held = true;
            let mut actions = self.frame(vec![], None, 0.02).0;
            actions.extend(self.frame(vec![], None, 0.02).0);
            self.accept_held = !let_go;
            actions.extend(self.frame(vec![], None, 0.02).0);
            actions
        }
    }

    fn in_rect(shape: &egui::Shape, rect: egui::Rect, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t)
                if rect
                    .expand(2.0)
                    .contains(t.pos + t.galley.rect.center().to_vec2()) =>
            {
                out.push(t.galley.text().to_owned())
            }
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| in_rect(s, rect, out)),
            _ => {}
        }
    }

    #[test]
    fn a_controller_alone_works_the_general_settings() {
        let mut page = Page::new();
        page.frame(vec![], None, 0.02);
        assert!(page.step_to("Show other players' names"));
        assert_eq!(page.accept(true), [Action::Nameplates(false)]);
        assert!(page.step_to("Story mode"));
        // The press that chose Story mode is still held: Yes is not there to
        // take it, so it never switches by itself.
        assert!(page.accept(false).is_empty());
        let (_, out) = page.frame(vec![], None, 0.02);
        let asked = "Switching reloads your last save and leaves the server. Switch now?";
        assert!(
            out.shapes
                .iter()
                .any(|s| find_text(&s.shape, asked).is_some())
        );
        assert!(
            !page.step_to("Yes, switch"),
            "Yes waits for the press to be let go"
        );
        // Let go, and a new press on Yes switches.
        page.accept_held = false;
        page.frame(vec![], None, 0.02);
        assert!(page.step_to("Yes, switch"));
        assert_eq!(page.accept(true), [Action::Mode { story: true }]);
    }

    #[test]
    fn the_name_distance_slider_moves_a_step_at_a_time() {
        let mut page = Page::new();
        page.frame(vec![], None, 0.02);
        assert!(page.step_to("Show other players' names"));
        // On to the slider (egui moves it the frame after), then right.
        page.step = 1;
        page.frame(vec![], None, 0.02);
        page.frame(vec![], None, 0.02);
        let key = |pressed| egui::Event::Key {
            key: egui::Key::ArrowRight,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Default::default(),
        };
        let mut actions = page.frame(vec![key(true)], None, 0.02).0;
        actions.extend(page.frame(vec![key(false)], None, 0.02).0);
        let next = crate::nameplates::DEFAULT_RANGE + crate::nameplates::RANGE_STEP;
        assert_eq!(actions, [Action::NameplateRange(next)]);
    }

    #[test]
    fn a_controller_steps_back_and_leaving_drops_the_question() {
        let mut page = Page::new();
        page.frame(vec![], None, 0.02);
        assert!(page.step_to("Check for updates"));
        // Back a step (egui moves it the frame after).
        page.step = -1;
        page.frame(vec![], None, 0.02);
        assert_eq!(
            page.focused().as_deref(),
            Some("Update FasterMP automatically")
        );
        assert!(page.step_to("Story mode"));
        page.accept(true);
        assert_eq!(page.state.mode_asked, Some(true));
        page.state.cancel();
        assert_eq!(page.state.mode_asked, None, "closing the settings drops it");
    }

    fn on_a_server() -> Vec<Player> {
        let player = |id, name: &str, me, ping, talking, muted| Player {
            id,
            name: name.into(),
            me,
            ping,
            talking,
            muted,
            fluxer: None,
        };
        vec![
            player(1, "Player", true, Some(40), false, false),
            player(7, "Ann", false, Some(120), true, false),
            player(9, "Bo", false, None, false, true),
        ]
    }

    #[test]
    fn a_players_id_shows_once_the_server_gave_it() {
        assert_eq!(shown_id(7).as_deref(), Some("#7"));
        assert_eq!(shown_id(0), None, "this player before the server says");
    }

    #[test]
    fn players_show_on_a_server_with_who_talks_their_ping_and_mute() {
        let mut page = Page::new();
        page.frame(vec![], None, 0.02);
        let (_, out) = page.frame(vec![], None, 0.02);
        let says = |out: &egui::FullOutput, text: &str| {
            out.shapes
                .iter()
                .any(|s| find_text(&s.shape, text).is_some())
        };
        assert!(!says(&out, "Players"), "off a server there is no list");
        page.players = Some(on_a_server());
        page.click("Players");
        assert_eq!(page.state.category(), Category::Players);
        let (_, out) = page.frame(vec![], None, 0.02);
        for text in [
            "3 players on this server.",
            "(you)",
            "Speaking",
            "Muted",
            "Quiet",
            "40 ms",
            "120 ms",
            "Unmute",
            "#1",
            "#7",
            "#9",
        ] {
            assert!(says(&out, text), "{text}");
        }
        // Mute is for the others only: one button each.
        assert_eq!(
            out.shapes
                .iter()
                .filter(|s| find_text(&s.shape, "Mute").is_some())
                .count(),
            1
        );
        assert_eq!(page.click("Mute"), [Action::Mute { id: 7, mute: true }]);
        assert_eq!(page.click("Unmute"), [Action::Mute { id: 9, mute: false }]);
        // No Fluxer accounts passed on: names are only names.
        assert!(!says(&out, "Click a name to open their Fluxer profile."));
        assert_eq!(page.click("Ann"), []);
        // A controller mutes too.
        assert!(page.step_to("Mute"));
        assert_eq!(page.accept(true), [Action::Mute { id: 7, mute: true }]);
        // The pad turns through Players too.
        page.tab = 1;
        page.frame(vec![], None, 0.02);
        assert_eq!(page.state.category(), Category::Voice);
        page.tab = -1;
        page.frame(vec![], None, 0.02);
        assert_eq!(page.state.category(), Category::Players);
        // Leaving the server: back to General.
        page.players = None;
        page.frame(vec![], None, 0.02);
        assert_eq!(page.state.category(), Category::General);
    }

    #[test]
    fn players_ids_in_chat_are_off_at_first_and_turned_on_from_players() {
        let mut page = Page::new();
        page.frame(vec![], None, 0.02);
        let listed = |page: &mut Page| {
            let (_, out) = page.frame(vec![], None, 0.02);
            out.shapes
                .iter()
                .any(|s| find_text(&s.shape, "Show player IDs in chat").is_some())
        };
        assert!(!listed(&mut page), "off a server: chat is not there either");
        page.players = Some(on_a_server());
        page.click("Players");
        assert!(listed(&mut page));
        assert_eq!(
            page.click("Show player IDs in chat"),
            [Action::ChatIds(true)]
        );
        page.chat_ids = true;
        assert_eq!(
            page.click("Show player IDs in chat"),
            [Action::ChatIds(false)]
        );
        assert_eq!(
            page.click("Filter swear words in chat"),
            [Action::ChatFilter(true)]
        );
        page.chat_filter = true;
        assert_eq!(
            page.click("Filter swear words in chat"),
            [Action::ChatFilter(false)]
        );
    }

    #[test]
    fn on_a_fluxer_server_a_name_opens_that_players_fluxer_profile() {
        let mut page = Page::new();
        page.frame(vec![], None, 0.02);
        let mut players = on_a_server();
        let profile = "https://fluxer.com/users/42".to_owned();
        players[1].fluxer = Some(profile.clone());
        // One's own name is no link, even with an account.
        players[0].fluxer = Some("https://fluxer.com/users/1".to_owned());
        page.players = Some(players);
        page.click("Players");
        let (_, out) = page.frame(vec![], None, 0.02);
        assert!(out.shapes.iter().any(|s| find_text(&s.shape, "Click a name to open their Fluxer profile.").is_some()));
        assert_eq!(page.click("Ann"), [Action::FluxerProfile(profile)]);
        assert_eq!(page.click("Player"), []);
        // Bo has none passed on.
        assert_eq!(page.click("Bo"), []);
    }
}
