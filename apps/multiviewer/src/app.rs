//! egui/eframe Multiviewer application.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect,
    RichText, Sense, Stroke, StrokeKind, TextureId, UiBuilder, Vec2,
};
use eframe::egui_wgpu::{RenderState, wgpu};
use omt_media::{
    AudioLevels, DiscoveredSource, GpuReceiveOptions, GpuReceiveShared, GpuReceiveWorker,
    GpuVideoContext, SessionState, SourceBrowser,
};
use suite_core::{
    Language, MultiviewerConfig, MultiviewerFit, MultiviewerPane, ThemePreference, UiChrome,
    install_egui_cjk_fonts, load_multiviewer_config, save_multiviewer_config,
};

use omt_multiviewer::layout::{self, LayoutHistory, PaneGeometry, Template};

type DiscoveryResult = Result<Vec<DiscoveredSource>, String>;

const DISCOVERY_INTERVAL: Duration = Duration::from_secs(3);
const FRAME_STALE_AFTER: Duration = Duration::from_secs(2);
const MIN_RETRY: Duration = Duration::from_secs(1);
const MAX_RETRY: Duration = Duration::from_secs(30);

/// Launch the Multiviewer window.
pub fn run_eframe(title: String, language: Language, theme: ThemePreference) -> anyhow::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1480.0, 900.0])
            .with_min_inner_size([900.0, 560.0])
            .with_title(title.clone())
            .with_app_id(suite_core::ToolId::Multiviewer.binary_name()),
        ..Default::default()
    };
    eframe::run_native(
        &title,
        options,
        Box::new(move |cc| {
            install_egui_cjk_fonts(&cc.egui_ctx);
            Ok(Box::new(MultiviewerApp::new(cc, language, theme)))
        }),
    )
    .map_err(|error| anyhow::anyhow!("eframe: {error}"))
}

struct SourceTexture {
    frame: omt_media::DecodedVideoGpuFrame,
    texture_id: TextureId,
}

struct SourceEntry {
    url: String,
    addresses: Vec<String>,
    worker: GpuReceiveWorker,
    shared: Arc<GpuReceiveShared>,
    texture: Option<SourceTexture>,
    last_frame_at: Option<Instant>,
    next_retry_at: Instant,
    retry_delay: Duration,
    unhealthy_since: Option<Instant>,
    state: SessionState,
    error: Option<String>,
}

impl SourceEntry {
    fn new(url: String, addresses: Vec<String>, gpu: GpuVideoContext) -> Self {
        let worker = GpuReceiveWorker::spawn(gpu);
        let shared = worker.shared();
        worker.connect(GpuReceiveOptions::multiview(url.clone(), addresses.clone()));
        Self {
            url,
            addresses,
            worker,
            shared,
            texture: None,
            last_frame_at: None,
            next_retry_at: Instant::now() + MIN_RETRY,
            retry_delay: MIN_RETRY,
            unhealthy_since: None,
            state: SessionState::Connecting,
            error: None,
        }
    }

    fn reconnect_now(&mut self) {
        self.worker.connect(GpuReceiveOptions::multiview(
            self.url.clone(),
            self.addresses.clone(),
        ));
        self.state = SessionState::Connecting;
        self.error = None;
        self.retry_delay = MIN_RETRY;
        self.next_retry_at = Instant::now() + MIN_RETRY;
        self.unhealthy_since = None;
    }
}

#[derive(Debug, Clone)]
enum Action {
    Template(Template),
    Undo,
    Redo,
    SplitQuad,
    MergeQuad,
    ClearPane,
    ToggleMeters,
    ToggleFullscreen,
    Select(u64),
    ToggleSelect(u64),
    Focus(u64),
    AssignAuto(String),
    Label { pane: u64, label: String },
    Fit { pane: u64, fit: MultiviewerFit },
    Retry(String),
}

/// Main application state.
pub struct MultiviewerApp {
    language: Language,
    theme: ThemePreference,
    last_theme_dark: Option<bool>,
    chrome: UiChrome,
    history: LayoutHistory,
    show_meters: bool,
    selected: Option<u64>,
    selection: BTreeSet<u64>,
    focus: Option<u64>,
    fullscreen: bool,
    fullscreen_applied: bool,
    url_input: String,
    notice: Option<String>,
    persist: bool,
    wgpu_state: Option<RenderState>,
    sources: BTreeMap<String, SourceEntry>,
    discovered: Vec<DiscoveredSource>,
    discovery_error: Option<String>,
    discovery_tx: Option<Sender<DiscoveryResult>>,
    discovery_rx: Option<Receiver<DiscoveryResult>>,
    last_discovery: Instant,
    drag_source: Option<String>,
    drag_pane: Option<u64>,
}

impl MultiviewerApp {
    fn new(cc: &eframe::CreationContext<'_>, language: Language, theme: ThemePreference) -> Self {
        let system_dark = matches!(cc.egui_ctx.system_theme(), Some(egui::Theme::Dark));
        let chrome = UiChrome::resolve(theme, system_dark);

        let (history, show_meters, notice, persist) = match load_multiviewer_config() {
            Ok(config) => (
                LayoutHistory::new(config.layout),
                config.show_meters,
                None,
                true,
            ),
            Err(error) => (
                LayoutHistory::new(MultiviewerConfig::default().layout),
                true,
                Some(format!(
                    "設定を読み込めませんでした。変更するまで元のファイルは上書きしません: {error}"
                )),
                false,
            ),
        };
        let selected = layout::panes(&history.current).first().map(|pane| pane.id);
        let mut selection = BTreeSet::new();
        if let Some(id) = selected {
            selection.insert(id);
        }
        Self {
            language,
            theme,
            last_theme_dark: None,
            chrome,
            history,
            show_meters,
            selected,
            selection,
            focus: None,
            fullscreen: false,
            fullscreen_applied: false,
            url_input: String::new(),
            notice,
            persist,
            wgpu_state: cc.wgpu_render_state.clone(),
            sources: BTreeMap::new(),
            discovered: Vec::new(),
            discovery_error: None,
            discovery_tx: None,
            discovery_rx: None,
            last_discovery: Instant::now() - DISCOVERY_INTERVAL,
            drag_source: None,
            drag_pane: None,
        }
    }

    fn japanese(&self) -> bool {
        self.language == Language::Japanese
    }

    fn text<'a>(&self, en: &'a str, ja: &'a str) -> &'a str {
        if self.japanese() { ja } else { en }
    }

    fn gpu_context(&self) -> Option<GpuVideoContext> {
        let state = self.wgpu_state.as_ref()?;
        Some(GpuVideoContext {
            device: Arc::new(state.device.clone()),
            queue: Arc::new(state.queue.clone()),
            gpu_lock: None,
        })
    }

    fn save(&mut self) {
        if !self.persist {
            return;
        }
        let config = MultiviewerConfig {
            schema_version: suite_core::MULTIVIEWER_SCHEMA_VERSION,
            layout: self.history.current.clone(),
            show_meters: self.show_meters,
        };
        if let Err(error) = save_multiviewer_config(&config) {
            self.notice = Some(format!("保存に失敗しました: {error}"));
        }
    }

    fn changed(&mut self) {
        self.persist = true;
        self.notice = None;
        self.save();
    }

    fn referenced_urls(&self) -> Vec<String> {
        let mut urls = Vec::new();
        for pane in layout::panes_for_sources(&self.history.current) {
            if !urls.contains(&pane) {
                urls.push(pane);
            }
        }
        urls
    }

    fn addresses_for(&self, url: &str) -> Vec<String> {
        self.discovered
            .iter()
            .find(|source| source.url == url)
            .map(|source| source.addresses.clone())
            .unwrap_or_default()
    }

    fn reconcile_sources(&mut self) {
        let referenced = self.referenced_urls();
        let gpu = self.gpu_context();
        let state = self.wgpu_state.clone();

        let stale: Vec<String> = self
            .sources
            .keys()
            .filter(|url| !referenced.contains(url))
            .cloned()
            .collect();
        for url in stale {
            if let Some(mut entry) = self.sources.remove(&url) {
                entry.worker.disconnect();
                if let (Some(entry_texture), Some(state)) = (entry.texture.take(), state.as_ref()) {
                    state
                        .renderer
                        .write()
                        .free_texture(&entry_texture.texture_id);
                }
            }
        }

        for url in referenced {
            if self.sources.contains_key(&url) {
                continue;
            }
            let Some(gpu) = gpu.clone() else {
                self.notice = Some(
                    self.text(
                        "The wgpu renderer is unavailable; GPU video cannot be displayed.",
                        "wgpu レンダラーが利用できないため、GPU 映像を表示できません。",
                    )
                    .to_string(),
                );
                continue;
            };
            let addresses = self.addresses_for(&url);
            self.sources
                .insert(url.clone(), SourceEntry::new(url, addresses, gpu));
        }
    }

    fn poll_sources(&mut self) {
        let Some(state) = self.wgpu_state.clone() else {
            return;
        };
        let now = Instant::now();
        for entry in self.sources.values_mut() {
            let mut newest = entry.shared.take_latest();
            while let Some(frame) = entry.shared.take_latest() {
                newest = Some(frame);
            }
            if let Some(frame) = newest {
                let view = frame
                    .texture
                    .create_view(&wgpu::TextureViewDescriptor::default());
                let texture_id = match entry.texture.as_ref() {
                    Some(existing) => {
                        state
                            .renderer
                            .write()
                            .update_egui_texture_from_wgpu_texture(
                                &state.device,
                                &view,
                                wgpu::FilterMode::Linear,
                                existing.texture_id,
                            );
                        existing.texture_id
                    }
                    None => state.renderer.write().register_native_texture(
                        &state.device,
                        &view,
                        wgpu::FilterMode::Linear,
                    ),
                };
                // Replace the owned texture only after the renderer has a view
                // of the new one. Both textures stay on the same device.
                entry.texture = Some(SourceTexture { frame, texture_id });
                entry.last_frame_at = Some(now);
            }
            entry.state = entry.shared.state();
            entry.error = entry.shared.error();
            if entry.state == SessionState::Connected {
                entry.retry_delay = MIN_RETRY;
                entry.next_retry_at = now + MIN_RETRY;
                entry.unhealthy_since = None;
            } else if entry.state == SessionState::Reconnecting {
                let since = *entry.unhealthy_since.get_or_insert(now);
                if since.elapsed() >= Duration::from_secs(4) {
                    // The transport normally reconnects on its own. If its
                    // supervisor is still waiting after several backoff
                    // cycles, replace the session instead of leaving a tile
                    // stuck in Reconnecting forever.
                    entry.worker.connect(GpuReceiveOptions::multiview(
                        entry.url.clone(),
                        entry.addresses.clone(),
                    ));
                    entry.state = SessionState::Connecting;
                    entry.error = None;
                    entry.unhealthy_since = Some(now);
                    entry.retry_delay = (entry.retry_delay * 2).min(MAX_RETRY);
                }
            } else if entry.state == SessionState::Stopped
                && entry.error.is_some()
                && now >= entry.next_retry_at
            {
                entry.worker.connect(GpuReceiveOptions::multiview(
                    entry.url.clone(),
                    entry.addresses.clone(),
                ));
                entry.next_retry_at = now + entry.retry_delay;
                entry.retry_delay = (entry.retry_delay * 2).min(MAX_RETRY);
                entry.error = None;
                entry.unhealthy_since = Some(now);
            }
        }
    }

    fn poll_discovery(&mut self) {
        if let Some(rx) = self.discovery_rx.as_ref() {
            match rx.try_recv() {
                Ok(Ok(sources)) => {
                    self.discovered = sources;
                    self.discovery_error = None;
                    self.discovery_rx = None;
                    self.discovery_tx = None;
                }
                Ok(Err(error)) => {
                    self.discovery_error = Some(error);
                    self.discovery_rx = None;
                    self.discovery_tx = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.discovery_error = Some(
                        self.text(
                            "The discovery worker stopped.",
                            "ソース検索のワーカーが停止しました。",
                        )
                        .to_string(),
                    );
                    self.discovery_rx = None;
                    self.discovery_tx = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if self.discovery_rx.is_none() && self.last_discovery.elapsed() >= DISCOVERY_INTERVAL {
            self.last_discovery = Instant::now();
            let (tx, rx) = channel();
            self.discovery_tx = Some(tx.clone());
            self.discovery_rx = Some(rx);
            thread::spawn(move || {
                let mut browser = SourceBrowser::new();
                let result = browser
                    .refresh(Duration::from_secs(1))
                    .map(|sources| sources.to_vec())
                    .map_err(|error| error.to_string());
                let _ = tx.send(result);
            });
        }
    }

    fn apply_actions(&mut self, actions: Vec<Action>) {
        for action in actions {
            match action {
                Action::Template(template) => {
                    self.history.replace(template.build());
                    let first = layout::panes(&self.history.current).first().map(|p| p.id);
                    self.selection.clear();
                    self.selected = first;
                    if let Some(id) = first {
                        self.selection.insert(id);
                    }
                    self.focus = None;
                    self.changed();
                }
                Action::Undo => {
                    if self.history.undo() {
                        self.ensure_selection();
                        self.changed();
                    }
                }
                Action::Redo => {
                    if self.history.redo() {
                        self.ensure_selection();
                        self.changed();
                    }
                }
                Action::SplitQuad => {
                    let Some(selected) = self.selected else {
                        continue;
                    };
                    if layout::panes(&self.history.current).len() + 3 > 64 {
                        self.notice = Some(
                            self.text(
                                "A layout can contain at most 64 panes.",
                                "1 つのレイアウトに置けるペインは 64 個までです。",
                            )
                            .to_string(),
                        );
                        continue;
                    }
                    let Some(new_ids) = layout::next_pane_ids::<3>(&self.history.current) else {
                        self.notice = Some(
                            self.text(
                                "No pane ids remain in this layout.",
                                "このレイアウトに割り当てられるペイン ID が残っていません。",
                            )
                            .to_string(),
                        );
                        continue;
                    };
                    let mut next = self.history.current.clone();
                    if layout::split_pane_quad(&mut next, selected, new_ids) {
                        self.history.replace(next);
                        self.select_single(selected);
                        self.focus = None;
                        self.changed();
                    }
                }
                Action::MergeQuad => {
                    let ids = self.selected_ids();
                    if let Some((next, kept)) = layout::merge_quad(&self.history.current, &ids) {
                        let cleared = layout::panes(&self.history.current).iter().any(|pane| {
                            ids.contains(&pane.id) && pane.id != kept && pane.url.is_some()
                        });
                        self.history.replace(next);
                        self.select_single(kept);
                        self.focus = None;
                        self.changed();
                        if cleared {
                            self.notice = Some(
                                self.text(
                                    "Merged 4 tiles. The top-left source was kept; sources in the other tiles were cleared.",
                                    "4 タイルを結合しました。左上のソースを残し、他のソースは解除しました。",
                                )
                                .to_string(),
                            );
                        }
                    }
                }
                Action::ClearPane => {
                    let Some(selected) = self.selected else {
                        continue;
                    };
                    let mut next = self.history.current.clone();
                    if layout::update_pane(&mut next, selected, |url, label, fit| {
                        *url = None;
                        label.clear();
                        *fit = MultiviewerFit::Fit;
                    }) && next != self.history.current
                    {
                        self.history.replace(next);
                        self.changed();
                    }
                }
                Action::ToggleMeters => {
                    self.show_meters = !self.show_meters;
                    self.changed();
                }
                Action::ToggleFullscreen => {
                    self.fullscreen = !self.fullscreen;
                }
                Action::Select(pane) => self.select_single(pane),
                Action::ToggleSelect(pane) => self.toggle_selection(pane),
                Action::Focus(pane) => self.focus = Some(pane),
                Action::AssignAuto(url) => {
                    if let Some(pane) =
                        layout::first_empty_pane(&self.history.current).or(self.selected)
                    {
                        self.assign_source(pane, url);
                    } else {
                        self.notice = Some(
                            self.text(
                                "No empty pane. Select a pane to replace its source.",
                                "空きペインがありません。置き換えるペインを選んでください。",
                            )
                            .to_string(),
                        );
                    }
                }
                Action::Label { pane, label } => {
                    let mut next = self.history.current.clone();
                    layout::update_pane(&mut next, pane, |_, current, _| {
                        *current = label.clone();
                    });
                    if next != self.history.current {
                        self.history.replace(next);
                        self.changed();
                    }
                }
                Action::Fit { pane, fit } => {
                    let mut next = self.history.current.clone();
                    layout::update_pane(&mut next, pane, |_, _, current| {
                        *current = fit;
                    });
                    if next != self.history.current {
                        self.history.replace(next);
                        self.changed();
                    }
                }
                Action::Retry(url) => {
                    if let Some(entry) = self.sources.get_mut(&url) {
                        entry.reconnect_now();
                    }
                }
            }
        }
    }

    fn ensure_selection(&mut self) {
        let existing: BTreeSet<u64> = layout::panes(&self.history.current)
            .into_iter()
            .map(|pane| pane.id)
            .collect();
        self.selection.retain(|id| existing.contains(id));
        if self.selected.is_some_and(|id| existing.contains(&id)) {
            if let Some(selected) = self.selected {
                self.selection.insert(selected);
            }
            return;
        }
        self.selected = self
            .selection
            .iter()
            .next()
            .copied()
            .or_else(|| existing.iter().next().copied());
        if let Some(selected) = self.selected {
            self.selection.insert(selected);
        }
    }

    fn select_single(&mut self, pane: u64) {
        self.selected = Some(pane);
        self.selection.clear();
        self.selection.insert(pane);
    }

    fn toggle_selection(&mut self, pane: u64) {
        if self.selection.remove(&pane) {
            if self.selected == Some(pane) {
                self.selected = self.selection.iter().next().copied();
            }
        } else {
            self.selection.insert(pane);
            self.selected = Some(pane);
        }
    }

    fn selected_ids(&self) -> Vec<u64> {
        self.selection.iter().copied().collect()
    }

    fn assign_source(&mut self, pane_id: u64, url: String) {
        let url = url.trim().to_string();
        if !url.starts_with("omt://") {
            self.notice = Some(
                self.text(
                    "Enter an omt:// URL.",
                    "omt:// で始まる URL を入力してください。",
                )
                .to_string(),
            );
            return;
        }
        let referenced = layout::panes_for_sources(&self.history.current);
        if !referenced.contains(&url) && referenced.len() >= 32 {
            self.notice = Some(
                self.text(
                    "A layout can reference at most 32 unique sources.",
                    "1 つのレイアウトで受信できるソースは 32 個までです。",
                )
                .to_string(),
            );
            return;
        }
        let mut next = self.history.current.clone();
        layout::update_pane(&mut next, pane_id, |current, label, _| {
            if current.as_deref() != Some(url.as_str()) && label.is_empty() {
                *label = url
                    .rsplit('/')
                    .next()
                    .filter(|part| !part.is_empty())
                    .unwrap_or("OMT")
                    .to_string();
            }
            *current = Some(url.clone());
        });
        if next != self.history.current {
            self.history.replace(next);
            self.select_single(pane_id);
            self.focus = None;
            self.changed();
        }
    }

    fn handle_keys(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        if ctx.input(|input| input.key_pressed(egui::Key::F11)) {
            actions.push(Action::ToggleFullscreen);
        }
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            if self.focus.is_some() {
                self.focus = None;
            } else if self.fullscreen {
                self.fullscreen = false;
            }
        }
        if ctx.input(|input| input.modifiers.command && input.key_pressed(egui::Key::Z)) {
            if ctx.input(|input| input.modifiers.shift) {
                actions.push(Action::Redo);
            } else {
                actions.push(Action::Undo);
            }
        }
        if ctx.input(|input| input.modifiers.command && input.key_pressed(egui::Key::Y)) {
            actions.push(Action::Redo);
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let chrome = self.chrome;
        egui::Panel::top("mv-top")
            .frame(
                Frame::NONE
                    .fill(chrome.panel)
                    .inner_margin(Margin::symmetric(14, 8)),
            )
            .show_separator_line(true)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.menu_button(self.text("Layout", "レイアウト"), |ui| {
                        ui.set_min_width(300.0);
                        ui.label(
                            RichText::new(
                                self.text("All tiles are 16:9.", "すべてのタイルは 16:9 です。"),
                            )
                            .small()
                            .color(chrome.text_muted),
                        );
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            for template in Template::ALL {
                                if template_thumb(ui, template, self.japanese(), chrome) {
                                    actions.push(Action::Template(template));
                                    ui.close();
                                }
                            }
                        });
                    });
                    ui.separator();
                    let can_undo = self.history.can_undo();
                    let can_redo = self.history.can_redo();
                    if ui
                        .add_enabled(
                            can_undo,
                            egui::Button::new(self.text("Undo", "元に戻す"))
                                .frame_when_inactive(false),
                        )
                        .clicked()
                    {
                        actions.push(Action::Undo);
                    }
                    if ui
                        .add_enabled(
                            can_redo,
                            egui::Button::new(self.text("Redo", "やり直す"))
                                .frame_when_inactive(false),
                        )
                        .clicked()
                    {
                        actions.push(Action::Redo);
                    }
                    if self.selection.len() > 1 {
                        ui.separator();
                        let ids = self.selected_ids();
                        let mergeable = layout::merge_quad(&self.history.current, &ids).is_some();
                        let count = if self.japanese() {
                            format!("{} 個選択", ids.len())
                        } else {
                            format!("{} selected", ids.len())
                        };
                        ui.label(RichText::new(count).small().color(chrome.text_muted));
                        let tooltip = if mergeable {
                            self.text(
                                "Merge the four selected tiles into the top-left tile. Sources in the other tiles are cleared.",
                                "選択した 4 タイルを左上のタイルに結合します。他のタイルのソースは解除されます。",
                            )
                        } else {
                            self.text(
                                "Select four equal tiles forming a 2×2 block to merge them.",
                                "同じサイズの 4 タイルを 2×2 に選択して結合します。",
                            )
                        };
                        if ui
                            .add_enabled(
                                mergeable,
                                egui::Button::new(self.text("Merge", "結合")),
                            )
                            .on_hover_text(tooltip)
                            .clicked()
                        {
                            actions.push(Action::MergeQuad);
                        }
                    }
                    ui.separator();
                    if ui
                        .add(egui::Button::selectable(
                            self.show_meters,
                            self.text("Meters", "メーター"),
                        ))
                        .clicked()
                    {
                        actions.push(Action::ToggleMeters);
                    }
                    if ui
                        .add(egui::Button::selectable(
                            self.fullscreen,
                            self.text("Fullscreen", "全画面"),
                        ))
                        .on_hover_text("F11 / Esc")
                        .clicked()
                    {
                        actions.push(Action::ToggleFullscreen);
                    }
                    if self.focus.is_some() {
                        ui.separator();
                        if ui
                            .add(egui::Button::selectable(
                                true,
                                self.text("Focus", "フォーカス"),
                            ))
                            .on_hover_text(self.text("Exit focus (Esc)", "フォーカスを解除 (Esc)"))
                            .clicked()
                        {
                            self.focus = None;
                        }
                    }
                });
            });
    }

    fn side_panel(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let chrome = self.chrome;
        egui::Panel::left("mv-sources")
            .resizable(true)
            .default_size(300.0)
            .min_size(240.0)
            .max_size(440.0)
            .frame(
                Frame::NONE
                    .fill(chrome.panel)
                    .inner_margin(Margin::symmetric(14, 12)),
            )
            .show_separator_line(true)
            .show(ui, |ui| {
                ui.label(
                    RichText::new(self.text("Sources", "ソース"))
                        .size(16.0)
                        .strong()
                        .color(chrome.text),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.url_input)
                            .hint_text("omt://host/source")
                            .desired_width((ui.available_width() - 88.0).max(80.0)),
                    );
                    let assign = egui::Button::new(
                        RichText::new(self.text("Assign", "割り当て")).color(Color32::WHITE),
                    )
                    .fill(chrome.accent);
                    if ui.add(assign).clicked() {
                        actions.push(Action::AssignAuto(self.url_input.clone()));
                    }
                });
                ui.add_space(12.0);

                section_title(ui, chrome, self.text("LAN sources", "LAN のソース"));
                if let Some(error) = self.discovery_error.as_ref() {
                    Frame::new()
                        .fill(chrome.surface)
                        .stroke(Stroke::new(1.0, chrome.danger))
                        .corner_radius(CornerRadius::from(6.0))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(self.text("Discovery failed:", "ソース検索に失敗:"))
                                    .small()
                                    .strong()
                                    .color(chrome.danger),
                            );
                            ui.label(RichText::new(error).small().color(chrome.danger));
                        });
                } else if self.discovered.is_empty() {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(12.0));
                        ui.label(
                            RichText::new(
                                self.text("Looking for OMT sources…", "OMT ソースを検索中…"),
                            )
                            .small()
                            .color(chrome.text_muted),
                        );
                    });
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("mv-discovered")
                        .max_height(220.0)
                        .show(ui, |ui| {
                            let discovered = self.discovered.clone();
                            for source in &discovered {
                                ui.horizontal(|ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui
                                            .add(
                                                egui::Button::new(self.text("Assign", "割り当て"))
                                                    .frame_when_inactive(false),
                                            )
                                            .clicked()
                                        {
                                            actions.push(Action::AssignAuto(source.url.clone()));
                                        }
                                        let response = ui
                                            .add(
                                                egui::Label::new(
                                                    RichText::new(&source.name)
                                                        .color(chrome.text)
                                                        .strong(),
                                                )
                                                .sense(Sense::drag())
                                                .truncate(),
                                            )
                                            .on_hover_text(&source.url);
                                        if response.drag_started() {
                                            self.drag_source = Some(source.url.clone());
                                        }
                                    });
                                });
                                ui.label(
                                    RichText::new(&source.host)
                                        .size(11.0)
                                        .color(chrome.text_muted),
                                );
                                ui.add_space(6.0);
                            }
                        });
                }
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);

                if let Some(selected) = self.selected
                    && let Some(pane) = layout::pane_snapshot(&self.history.current, selected)
                {
                    ui.horizontal(|ui| {
                        section_title(ui, chrome, self.text("Selected tile", "選択中のタイル"));
                        ui.label(
                            RichText::new(format!("#{selected}"))
                                .small()
                                .color(chrome.text_muted),
                        );
                    });
                    ui.add_space(6.0);
                    Frame::new()
                        .fill(chrome.surface)
                        .stroke(Stroke::new(1.0, chrome.border))
                        .corner_radius(CornerRadius::from(8.0))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            if let Some(url) = pane.url.as_ref() {
                                if let Some(entry) = self.sources.get(url) {
                                    ui.horizontal(|ui| {
                                        status_dot(ui, source_status_color(chrome, entry));
                                        ui.label(
                                            RichText::new(self.status_text(entry))
                                                .color(chrome.text)
                                                .strong(),
                                        );
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            self.text("Clear", "解除"),
                                                        )
                                                        .frame_when_inactive(false),
                                                    )
                                                    .clicked()
                                                {
                                                    actions.push(Action::ClearPane);
                                                }
                                            },
                                        );
                                    });
                                    if entry.error.is_some()
                                        && ui
                                            .button(self.text("Retry now", "今すぐ再試行"))
                                            .clicked()
                                    {
                                        actions.push(Action::Retry(url.clone()));
                                    }
                                }
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(url)
                                            .small()
                                            .monospace()
                                            .color(chrome.text_muted),
                                    )
                                    .truncate(),
                                );
                            } else {
                                ui.label(
                                    RichText::new(self.text("No source", "ソースなし"))
                                        .color(chrome.text_muted),
                                );
                            }
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(self.text("Label", "ラベル"))
                                        .size(12.0)
                                        .color(chrome.text_muted),
                                );
                                let mut label = pane.label.clone();
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(&mut label)
                                            .desired_width(ui.available_width()),
                                    )
                                    .changed()
                                {
                                    actions.push(Action::Label {
                                        pane: selected,
                                        label,
                                    });
                                }
                            });
                            ui.add_space(2.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(self.text("Picture", "映像"))
                                        .size(12.0)
                                        .color(chrome.text_muted),
                                );
                                ui.add_space(4.0);
                                if ui
                                    .add(egui::Button::selectable(
                                        pane.fit == MultiviewerFit::Fit,
                                        "Fit",
                                    ))
                                    .on_hover_text(self.text(
                                        "Show the whole picture; unused space is black.",
                                        "全体を表示します。余白は黒になります。",
                                    ))
                                    .clicked()
                                {
                                    actions.push(Action::Fit {
                                        pane: selected,
                                        fit: MultiviewerFit::Fit,
                                    });
                                }
                                if ui
                                    .add(egui::Button::selectable(
                                        pane.fit == MultiviewerFit::Fill,
                                        "Fill",
                                    ))
                                    .on_hover_text(self.text(
                                        "Keep aspect ratio and crop overflowing edges.",
                                        "縦横比を保ち、はみ出す端を切ります。",
                                    ))
                                    .clicked()
                                {
                                    actions.push(Action::Fit {
                                        pane: selected,
                                        fit: MultiviewerFit::Fill,
                                    });
                                }
                            });
                        });
                }
                if self.selection.len() <= 1 {
                    ui.add_space(8.0);
                    let hint = if cfg!(target_os = "macos") {
                        self.text(
                            "Shift-click or Cmd-click tiles to select more.",
                            "Shift クリックまたは ⌘ クリックで複数選択できます。",
                        )
                    } else {
                        self.text(
                            "Shift-click or Ctrl-click tiles to select more.",
                            "Shift クリックまたは Ctrl クリックで複数選択できます。",
                        )
                    };
                    ui.label(RichText::new(hint).size(11.0).color(chrome.text_muted));
                }
                if let Some(notice) = self.notice.as_ref() {
                    ui.add_space(10.0);
                    Frame::new()
                        .fill(chrome.surface)
                        .stroke(Stroke::new(1.0, chrome.danger))
                        .corner_radius(CornerRadius::from(6.0))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            ui.label(RichText::new(notice).small().color(chrome.danger));
                        });
                }
            });
    }

    fn status_text(&self, entry: &SourceEntry) -> String {
        if entry.error.is_some() && entry.state == SessionState::Stopped {
            return self
                .text("Connection failed — retrying", "接続失敗 — 再試行中")
                .to_string();
        }
        match entry.state {
            SessionState::Connecting => self.text("Connecting…", "接続中…").to_string(),
            SessionState::Reconnecting => self.text("Reconnecting…", "再接続中…").to_string(),
            SessionState::Stopping | SessionState::Stopped => {
                self.text("Stopped", "停止").to_string()
            }
            SessionState::Connected => {
                if entry
                    .last_frame_at
                    .is_some_and(|at| at.elapsed() <= FRAME_STALE_AFTER)
                {
                    self.text("Live", "表示中").to_string()
                } else {
                    self.text("Connected — no video", "接続済み — 映像なし")
                        .to_string()
                }
            }
        }
    }

    fn draw_canvas(&mut self, root_ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let ctx = root_ui.ctx().clone();
        let chrome = self.chrome;
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(chrome.bg))
            .show(root_ui, |ui| {
                let canvas = ui.available_rect_before_wrap();
                ui.allocate_rect(canvas, Sense::hover());
                let mut pane_geoms = layout::geometry(&self.history.current, canvas);
                if let Some(focus) = self.focus {
                    if let Some(pane) = pane_geoms.iter_mut().find(|pane| pane.id == focus) {
                        pane.rect = layout::fit_aspect(canvas, layout::TILE_ASPECT);
                        pane_geoms.retain(|pane| pane.id == focus);
                    } else {
                        self.focus = None;
                    }
                }

                let painter = ui.painter_at(canvas);
                // The mosaic is fitted inside the canvas, so the empty canvas
                // around it stays visible as a quiet frame.
                let mosaic = match self.focus {
                    Some(_) => layout::fit_aspect(canvas, layout::TILE_ASPECT),
                    None => layout::mosaic_rect(&self.history.current, canvas),
                };
                painter.rect_filled(
                    mosaic.expand(4.0),
                    CornerRadius::from(10.0),
                    Color32::from_black_alpha(45),
                );
                painter.rect_stroke(
                    mosaic,
                    CornerRadius::ZERO,
                    Stroke::new(1.0, chrome.border),
                    StrokeKind::Inside,
                );

                for geometry in &pane_geoms {
                    let Some(pane) = layout::pane_snapshot(&self.history.current, geometry.id)
                    else {
                        continue;
                    };
                    self.draw_pane(ui, &painter, geometry, &pane);
                    let response = ui.interact(
                        geometry.rect,
                        ui.scope_id().with(("mv-pane", geometry.id)),
                        Sense::click_and_drag(),
                    );
                    if response.clicked() {
                        let additive =
                            ctx.input(|input| input.modifiers.command || input.modifiers.shift);
                        if additive {
                            actions.push(Action::ToggleSelect(geometry.id));
                        } else {
                            actions.push(Action::Select(geometry.id));
                        }
                    }
                    if response.double_clicked() {
                        if self.focus == Some(geometry.id) {
                            self.focus = None;
                        } else {
                            actions.push(Action::Select(geometry.id));
                            actions.push(Action::Focus(geometry.id));
                        }
                    }
                    response.context_menu(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} #{id}",
                                self.text("Tile", "タイル"),
                                id = geometry.id
                            ))
                            .strong()
                            .color(chrome.text),
                        );
                        if self.selection.len() > 1 && self.selection.contains(&geometry.id) {
                            let ids = self.selected_ids();
                            let mergeable =
                                layout::merge_quad(&self.history.current, &ids).is_some();
                            if ui
                                .add_enabled(
                                    mergeable,
                                    egui::Button::new(
                                        self.text("Merge 4 tiles", "4 タイルを結合"),
                                    ),
                                )
                                .on_hover_text(self.text(
                                    "Merge the selected tiles into the top-left tile. Sources in the other tiles are cleared.",
                                    "選択したタイルを左上に結合します。他のタイルのソースは解除されます。",
                                ))
                                .clicked()
                            {
                                actions.push(Action::MergeQuad);
                                ui.close();
                            }
                            ui.separator();
                        }
                        if ui
                            .button(self.text("Split into 4", "4分割"))
                            .on_hover_text(self.text(
                                "Divide this tile into a 2×2 grid of 16:9 tiles.",
                                "このタイルを 2×2 の 16:9 タイルに分割します。",
                            ))
                            .clicked()
                        {
                            actions.push(Action::Select(geometry.id));
                            actions.push(Action::SplitQuad);
                            ui.close();
                        }
                        ui.separator();
                        if ui
                            .button(self.text("Clear source", "ソースを外す"))
                            .clicked()
                        {
                            actions.push(Action::Select(geometry.id));
                            actions.push(Action::ClearPane);
                            ui.close();
                        }
                    });
                    let header = Rect::from_min_size(
                        geometry.rect.min,
                        Vec2::new(geometry.rect.width(), geometry.rect.height().min(26.0)),
                    );
                    let drag = ui.interact(
                        header,
                        ui.scope_id().with(("mv-pane-drag", geometry.id)),
                        Sense::drag(),
                    );
                    if drag.drag_started() {
                        self.drag_pane = Some(geometry.id);
                        self.select_single(geometry.id);
                    }
                }

                // A visible toolbar on the selected tile makes the 2×2 split
                // discoverable without hunting through the top bar.
                if let Some(selected) = self.selected
                    && self.focus != Some(selected)
                    && let Some(geometry) = pane_geoms.iter().find(|pane| pane.id == selected)
                {
                    self.draw_tile_toolbar(ui, geometry, actions);
                }

                // Highlight the tile that will receive the dragged source.
                if self.drag_source.is_some()
                    && let Some(pointer) = ctx.input(|input| input.pointer.interact_pos())
                    && let Some(target) = pane_geoms
                        .iter()
                        .rev()
                        .find(|pane| pane.rect.contains(pointer))
                {
                    let accent = chrome.accent;
                    painter.rect_filled(
                        target.rect,
                        CornerRadius::ZERO,
                        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 90),
                    );
                    painter.rect_stroke(
                        target.rect,
                        CornerRadius::ZERO,
                        Stroke::new(2.0, accent),
                        StrokeKind::Inside,
                    );
                    painter.text(
                        target.rect.center(),
                        Align2::CENTER_CENTER,
                        self.text("Release to place source", "ここに配置"),
                        FontId::proportional(14.0),
                        Color32::WHITE,
                    );
                }

                if self.focus.is_some() {
                    let text = self.text("Esc to exit focus", "Esc でフォーカス解除");
                    let galley = painter.layout_no_wrap(
                        text.to_string(),
                        FontId::proportional(11.0),
                        chrome.text,
                    );
                    let size = galley.size();
                    let hint = Rect::from_min_size(
                        Pos2::new(canvas.right() - size.x - 24.0, canvas.top() + 12.0),
                        size + Vec2::new(16.0, 8.0),
                    );
                    painter.rect_filled(hint, CornerRadius::from(6.0), chrome.panel);
                    painter.galley(hint.center() - size / 2.0, galley, chrome.text);
                }

                if (self.drag_source.is_some() || self.drag_pane.is_some())
                    && ctx.input(|input| input.pointer.any_released())
                {
                    let pointer = ctx.input(|input| input.pointer.interact_pos());
                    if let Some(pointer) = pointer {
                        self.drop_at(pointer, &pane_geoms);
                    }
                }
            });
    }

    fn draw_tile_toolbar(
        &self,
        ui: &mut egui::Ui,
        geometry: &PaneGeometry,
        actions: &mut Vec<Action>,
    ) {
        let chrome = self.chrome;
        let pane = geometry.rect;
        let wide = pane.width() >= 180.0;
        let bar_width = if wide { 120.0 } else { 64.0 };
        if pane.width() < bar_width + 16.0 || pane.height() < 56.0 {
            return;
        }
        let bar_rect = Rect::from_min_size(
            Pos2::new(pane.right() - bar_width - 8.0, pane.top() + 8.0),
            Vec2::new(bar_width, 30.0),
        );
        let painter = ui.painter();
        painter.rect_filled(bar_rect, CornerRadius::from(6.0), chrome.panel);
        painter.rect_stroke(
            bar_rect,
            CornerRadius::from(6.0),
            Stroke::new(1.0, chrome.border),
            StrokeKind::Inside,
        );
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(bar_rect.shrink(2.0))
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                if wide {
                    let style = |text: &str| {
                        egui::Button::new(RichText::new(text).color(chrome.text))
                            .frame_when_inactive(false)
                    };
                    if ui
                        .add(style(self.text("Split into 4", "4分割")))
                        .on_hover_text(self.text(
                            "Divide this tile into a 2×2 grid of 16:9 tiles.",
                            "このタイルを 2×2 の 16:9 タイルに分割します。",
                        ))
                        .clicked()
                    {
                        actions.push(Action::Select(geometry.id));
                        actions.push(Action::SplitQuad);
                    }
                } else {
                    ui.menu_button(self.text("Edit", "編集"), |ui| {
                        if ui
                            .button(self.text("Split into 4", "4分割"))
                            .on_hover_text(self.text(
                                "Divide this tile into a 2×2 grid of 16:9 tiles.",
                                "このタイルを 2×2 の 16:9 タイルに分割します。",
                            ))
                            .clicked()
                        {
                            actions.push(Action::Select(geometry.id));
                            actions.push(Action::SplitQuad);
                            ui.close();
                        }
                    });
                }
            },
        );
    }

    fn draw_pane(
        &self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        geometry: &PaneGeometry,
        pane: &MultiviewerPane,
    ) {
        let chrome = self.chrome;
        let rect = geometry.rect;
        painter.rect_filled(rect, CornerRadius::ZERO, chrome.surface);
        // The tile itself is exactly 16:9, so the picture uses the whole tile.
        // The label footer is drawn over it as an overlay instead of shrinking
        // the picture area (which would break the 16:9 fit).
        let show_bar = rect.height() >= 28.0 && rect.width() >= 54.0;
        let content = rect;
        let entry = pane.url.as_ref().and_then(|url| self.sources.get(url));
        let mut has_fresh_video = false;
        if let Some(entry) = entry
            && let Some(texture) = entry.texture.as_ref()
        {
            let source_size = Vec2::new(texture.frame.width as f32, texture.frame.height as f32);
            if source_size.x > 0.0
                && source_size.y > 0.0
                && content.width() > 1.0
                && content.height() > 1.0
            {
                let (target, uv) = layout::picture_rect(content, source_size, pane.fit);
                painter.image(texture.texture_id, target, uv, Color32::WHITE);
                has_fresh_video = entry
                    .last_frame_at
                    .is_some_and(|at| at.elapsed() <= FRAME_STALE_AFTER);
            }
        }

        let footer_offset = if show_bar { 12.0 } else { 0.0 };
        if !has_fresh_video {
            let center = content.center() - Vec2::new(0.0, footer_offset);
            if content.height() > 46.0 && content.width() > 80.0 {
                match entry {
                    None => {
                        if self.selected == Some(pane.id) {
                            painter.text(
                                center,
                                Align2::CENTER_CENTER,
                                self.text("Drop a source", "ソースをドロップ"),
                                FontId::proportional(13.0),
                                chrome.text_muted,
                            );
                        }
                    }
                    Some(entry) => {
                        let detail = entry.error.clone();
                        painter.text(
                            center - Vec2::new(0.0, if detail.is_some() { 8.0 } else { 0.0 }),
                            Align2::CENTER_CENTER,
                            self.status_text(entry),
                            FontId::proportional(14.0),
                            chrome.text,
                        );
                        if let Some(detail) = detail {
                            let short: String = detail.chars().take(100).collect();
                            painter.text(
                                center + Vec2::new(0.0, 12.0),
                                Align2::CENTER_CENTER,
                                short,
                                FontId::proportional(11.0),
                                chrome.danger,
                            );
                        }
                    }
                }
            }
        } else if entry.is_some_and(|entry| entry.state != SessionState::Connected) {
            painter.rect_filled(content, CornerRadius::ZERO, Color32::from_black_alpha(115));
            painter.text(
                content.center() - Vec2::new(0.0, footer_offset),
                Align2::CENTER_CENTER,
                entry
                    .map(|entry| self.status_text(entry))
                    .unwrap_or_default(),
                FontId::proportional(13.0),
                Color32::WHITE,
            );
        }

        if show_bar {
            let bar = Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - 24.0), rect.max);
            painter.rect_filled(
                bar,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(
                    chrome.panel.r(),
                    chrome.panel.g(),
                    chrome.panel.b(),
                    225,
                ),
            );
            let label = if !pane.label.is_empty() {
                pane.label.clone()
            } else if let Some(url) = pane.url.as_ref() {
                url.rsplit('/').next().unwrap_or(url).to_string()
            } else {
                format!("{} {}", self.text("Tile", "タイル"), pane.id)
            };
            let mut text_left = bar.left() + 8.0;
            if let Some(entry) = entry {
                painter.circle_filled(
                    Pos2::new(text_left + 3.0, bar.center().y),
                    3.5,
                    source_status_color(chrome, entry),
                );
                text_left += 12.0;
            }
            painter.text(
                Pos2::new(text_left, bar.center().y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(12.0),
                if entry.is_some() {
                    chrome.text
                } else {
                    chrome.text_muted
                },
            );
            if has_fresh_video
                && self.show_meters
                && rect.width() >= 150.0
                && let Some(entry) = entry
            {
                draw_meter(painter, bar, entry.shared.audio_levels(), chrome);
            }
        }
        // A quiet border keeps neighbouring tiles visually separate.
        painter.rect_stroke(
            rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, chrome.border),
            StrokeKind::Inside,
        );
        if self.selection.contains(&pane.id) {
            let width = if self.selected == Some(pane.id) {
                2.0
            } else {
                1.5
            };
            painter.rect_stroke(
                rect,
                CornerRadius::ZERO,
                Stroke::new(width, chrome.accent),
                StrokeKind::Inside,
            );
        }
        let _ = ui;
    }

    fn drop_at(&mut self, pointer: Pos2, panes: &[PaneGeometry]) {
        let Some(target) = panes.iter().rev().find(|pane| pane.rect.contains(pointer)) else {
            self.drag_source = None;
            self.drag_pane = None;
            return;
        };
        if let Some(url) = self.drag_source.take() {
            self.assign_source(target.id, url);
        }
        if let Some(dragged) = self.drag_pane.take()
            && dragged != target.id
        {
            let mut next = self.history.current.clone();
            if layout::swap_panes(&mut next, dragged, target.id) {
                self.history.replace(next);
                self.changed();
            }
        }
    }

    fn apply_theme_if_needed(&mut self, ctx: &egui::Context) {
        let system_dark = matches!(ctx.system_theme(), Some(egui::Theme::Dark));
        let dark = match self.theme {
            ThemePreference::Dark => true,
            ThemePreference::Light => false,
            ThemePreference::System => system_dark,
        };
        if self.last_theme_dark == Some(dark) {
            return;
        }
        self.chrome = UiChrome::resolve(self.theme, system_dark);
        self.chrome.apply_to_context(ctx, dark);
        ctx.all_styles_mut(|style| {
            style.spacing.button_padding = egui::vec2(10.0, 5.0);
            style.spacing.menu_margin = Margin::same(8);
            for widget in [
                &mut style.visuals.widgets.noninteractive,
                &mut style.visuals.widgets.inactive,
                &mut style.visuals.widgets.hovered,
                &mut style.visuals.widgets.active,
                &mut style.visuals.widgets.open,
            ] {
                widget.corner_radius = CornerRadius::from(6.0);
            }
            style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, self.chrome.border);
            style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, self.chrome.text_muted);
            style.visuals.widgets.active.bg_stroke = Stroke::new(1.0, self.chrome.accent);
            style.visuals.window_corner_radius = CornerRadius::from(8.0);
            style.visuals.menu_corner_radius = CornerRadius::from(8.0);
        });
        self.last_theme_dark = Some(dark);
    }
}

impl eframe::App for MultiviewerApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.apply_theme_if_needed(&ctx);
        let mut actions = Vec::new();
        self.handle_keys(&ctx, &mut actions);
        self.poll_discovery();
        self.reconcile_sources();
        self.poll_sources();
        self.top_bar(ui, &mut actions);
        self.side_panel(ui, &mut actions);
        self.draw_canvas(ui, &mut actions);
        self.apply_actions(actions);
        if self.fullscreen_applied != self.fullscreen {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
            self.fullscreen_applied = self.fullscreen;
        }
        if !self.sources.is_empty() || self.discovery_rx.is_some() {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }
}

fn template_thumb(ui: &mut egui::Ui, template: Template, japanese: bool, chrome: UiChrome) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(72.0, 74.0), Sense::click());
    let fill = if response.hovered() {
        chrome.surface_active
    } else {
        chrome.surface
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::from(6.0), fill);
    if response.hovered() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::from(6.0),
            Stroke::new(1.0, chrome.accent),
            StrokeKind::Inside,
        );
    }
    let thumb = Rect::from_min_size(rect.min + Vec2::new(6.0, 6.0), Vec2::new(60.0, 42.0));
    let tile_color = if response.hovered() {
        chrome.accent
    } else {
        chrome.text_muted
    };
    for pane in layout::geometry(&template.build(), thumb) {
        ui.painter()
            .rect_filled(pane.rect.shrink(0.8), CornerRadius::from(1.0), tile_color);
    }
    ui.painter().text(
        Pos2::new(rect.center().x, rect.bottom() - 12.0),
        Align2::CENTER_CENTER,
        template.label(japanese),
        FontId::proportional(11.0),
        chrome.text,
    );
    response.clicked()
}

fn section_title(ui: &mut egui::Ui, chrome: UiChrome, title: &str) {
    ui.label(
        RichText::new(title)
            .size(11.0)
            .strong()
            .color(chrome.text_muted),
    );
}

fn status_dot(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, color);
}

fn source_status_color(chrome: UiChrome, entry: &SourceEntry) -> Color32 {
    if entry.error.is_some() && entry.state == SessionState::Stopped {
        return chrome.danger;
    }
    match entry.state {
        SessionState::Connected => {
            if entry
                .last_frame_at
                .is_some_and(|at| at.elapsed() <= FRAME_STALE_AFTER)
            {
                Color32::from_rgb(85, 205, 125)
            } else {
                Color32::from_rgb(245, 190, 65)
            }
        }
        SessionState::Connecting | SessionState::Reconnecting => Color32::from_rgb(245, 190, 65),
        SessionState::Stopping | SessionState::Stopped => chrome.text_muted,
    }
}

fn draw_meter(painter: &egui::Painter, bar: Rect, levels: AudioLevels, chrome: UiChrome) {
    if levels.channels == 0 {
        return;
    }
    let meter_w = (bar.width() * 0.24).clamp(44.0, 110.0);
    let right = bar.right() - 7.0;
    let left = right - meter_w;
    for (index, peak) in [levels.peak_l, levels.peak_r].into_iter().enumerate() {
        let y = bar.top() + 6.0 + index as f32 * 6.0;
        let track = Rect::from_min_size(Pos2::new(left, y), Vec2::new(meter_w, 3.0));
        painter.rect_filled(track, CornerRadius::from(1.0), chrome.border);
        let level = peak.clamp(0.0, 1.0);
        if level > 0.0001 {
            let color = if level > 0.94 {
                Color32::from_rgb(255, 85, 70)
            } else if level > 0.7 {
                Color32::from_rgb(245, 190, 65)
            } else {
                Color32::from_rgb(85, 205, 125)
            };
            let fill = Rect::from_min_size(
                Pos2::new(left, y),
                Vec2::new((meter_w * level).max(1.0), 3.0),
            );
            painter.rect_filled(fill, CornerRadius::from(1.0), color);
        }
    }
}
