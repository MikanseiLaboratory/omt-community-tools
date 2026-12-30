//! egui/eframe Multiviewer application.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Frame, Pos2, Rect, RichText, Sense,
    Stroke, StrokeKind, TextureId, Vec2,
};
use eframe::egui_wgpu::{RenderState, wgpu};
use omt_media::{
    AudioLevels, DiscoveredSource, GpuReceiveOptions, GpuReceiveShared, GpuReceiveWorker,
    GpuVideoContext, SessionState, SourceBrowser,
};
use suite_core::{
    Language, MultiviewerAxis, MultiviewerConfig, MultiviewerFit, MultiviewerPane, ThemePreference,
    install_egui_cjk_fonts, load_multiviewer_config, save_multiviewer_config,
};

use omt_multiviewer::layout::{
    self, Branch, LayoutHistory, MIN_PANE_EXTENT, PaneGeometry, Template,
};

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

struct HandleDrag {
    path: Vec<Branch>,
    node_rect: Rect,
    axis: MultiviewerAxis,
    start_ratio: f32,
    moved: bool,
}

#[derive(Debug, Clone)]
enum Action {
    Template(Template),
    Undo,
    Redo,
    Split(MultiviewerAxis),
    RemovePane,
    ClearPane,
    ToggleMeters,
    ToggleFullscreen,
    Select(u64),
    Focus(u64),
    AssignAuto(String),
    Label { pane: u64, label: String },
    Fit { pane: u64, fit: MultiviewerFit },
    Retry(String),
}

/// Main application state.
pub struct MultiviewerApp {
    language: Language,
    history: LayoutHistory,
    show_meters: bool,
    selected: Option<u64>,
    focus: Option<u64>,
    fullscreen: bool,
    fullscreen_applied: bool,
    url_input: String,
    notice: Option<String>,
    persist: bool,
    wgpu_state: Option<RenderState>,
    sources: BTreeMap<String, SourceEntry>,
    discovered: Vec<DiscoveredSource>,
    discovery_tx: Option<Sender<DiscoveryResult>>,
    discovery_rx: Option<Receiver<DiscoveryResult>>,
    last_discovery: Instant,
    drag_source: Option<String>,
    drag_pane: Option<u64>,
    drag_handle: Option<HandleDrag>,
}

impl MultiviewerApp {
    fn new(cc: &eframe::CreationContext<'_>, language: Language, theme: ThemePreference) -> Self {
        let system_dark = matches!(cc.egui_ctx.system_theme(), Some(egui::Theme::Dark));
        let dark = match theme {
            ThemePreference::Dark => true,
            ThemePreference::Light => false,
            ThemePreference::System => system_dark,
        };
        cc.egui_ctx.set_visuals(if dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        });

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
        let (tx, rx) = channel();
        Self {
            language,
            history,
            show_meters,
            selected,
            focus: None,
            fullscreen: false,
            fullscreen_applied: false,
            url_input: String::new(),
            notice,
            persist,
            wgpu_state: cc.wgpu_render_state.clone(),
            sources: BTreeMap::new(),
            discovered: Vec::new(),
            discovery_tx: Some(tx),
            discovery_rx: Some(rx),
            last_discovery: Instant::now() - DISCOVERY_INTERVAL,
            drag_source: None,
            drag_pane: None,
            drag_handle: None,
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
                    self.discovery_rx = None;
                    self.discovery_tx = None;
                }
                Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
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
                    .refresh(Duration::from_millis(700))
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
                    self.selected = layout::panes(&self.history.current).first().map(|p| p.id);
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
                Action::Split(axis) => {
                    let Some(selected) = self.selected else {
                        continue;
                    };
                    if layout::panes(&self.history.current).len() >= 64 {
                        self.notice = Some(
                            self.text(
                                "A layout can contain at most 64 panes.",
                                "1 つのレイアウトに置けるペインは 64 個までです。",
                            )
                            .to_string(),
                        );
                        continue;
                    }
                    let new_id = layout::next_pane_id(&self.history.current);
                    self.history.checkpoint();
                    if layout::split_pane(&mut self.history.current, selected, axis, new_id) {
                        self.selected = Some(new_id);
                        self.changed();
                    } else {
                        self.history.discard_noop_checkpoint();
                    }
                }
                Action::RemovePane => {
                    let Some(selected) = self.selected else {
                        continue;
                    };
                    if let Some(next) = layout::remove_pane(&self.history.current, selected) {
                        self.history.replace(next);
                        self.ensure_selection();
                        self.focus = None;
                        self.changed();
                    } else {
                        self.notice = Some(
                            self.text(
                                "The last pane cannot be removed. Clear its source instead.",
                                "最後のペインは削除できません。ソースを外してください。",
                            )
                            .to_string(),
                        );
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
                Action::Select(pane) => self.selected = Some(pane),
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
        if self
            .selected
            .is_some_and(|id| layout::pane_snapshot(&self.history.current, id).is_some())
        {
            return;
        }
        self.selected = layout::panes(&self.history.current)
            .first()
            .map(|pane| pane.id);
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
            self.selected = Some(pane_id);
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
        egui::Panel::top("mv-top").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(self.text("Layout", "レイアウト")).strong());
                for template in Template::ALL {
                    if ui
                        .button(template.label(self.japanese()))
                        .on_hover_text(self.text(
                            "Start from this template. Every divider stays editable.",
                            "この形から開始します。適用後もすべての境界を編集できます。",
                        ))
                        .clicked()
                    {
                        actions.push(Action::Template(template));
                    }
                }
                ui.separator();
                let can_undo = self.history.can_undo();
                let can_redo = self.history.can_redo();
                if ui.add_enabled(can_undo, egui::Button::new("↶")).clicked() {
                    actions.push(Action::Undo);
                }
                if ui.add_enabled(can_redo, egui::Button::new("↷")).clicked() {
                    actions.push(Action::Redo);
                }
                ui.separator();
                let has_pane = self.selected.is_some();
                if ui
                    .add_enabled(
                        has_pane,
                        egui::Button::new(self.text("Split ↔", "左右に分割")),
                    )
                    .clicked()
                {
                    actions.push(Action::Split(MultiviewerAxis::Columns));
                }
                if ui
                    .add_enabled(
                        has_pane,
                        egui::Button::new(self.text("Split ↕", "上下に分割")),
                    )
                    .clicked()
                {
                    actions.push(Action::Split(MultiviewerAxis::Rows));
                }
                if ui
                    .add_enabled(
                        has_pane,
                        egui::Button::new(self.text("Remove pane", "ペインを削除")),
                    )
                    .clicked()
                {
                    actions.push(Action::RemovePane);
                }
                if ui
                    .add_enabled(
                        has_pane,
                        egui::Button::new(self.text("Clear source", "ソースを外す")),
                    )
                    .clicked()
                {
                    actions.push(Action::ClearPane);
                }
                ui.separator();
                if ui
                    .selectable_label(self.show_meters, self.text("Meters", "メーター"))
                    .clicked()
                {
                    actions.push(Action::ToggleMeters);
                }
                if ui
                    .selectable_label(self.fullscreen, self.text("Fullscreen", "全画面"))
                    .on_hover_text("F11 / Esc")
                    .clicked()
                {
                    actions.push(Action::ToggleFullscreen);
                }
            });
            ui.add_space(4.0);
        });
    }

    fn side_panel(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        egui::Panel::left("mv-sources")
            .resizable(true)
            .default_size(300.0)
            .min_size(230.0)
            .max_size(440.0)
            .show(ui, |ui| {
                ui.add_space(8.0);
                ui.heading(self.text("Sources", "ソース"));
                ui.label(
                    RichText::new(self.text(
                        "Click Assign, or drag a source onto a pane. Drop near an edge to split.",
                        "「割当」を押すか、ソースをペインへドラッグします。端に落とすと分割します。",
                    ))
                    .small()
                    .weak(),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.url_input)
                            .hint_text("omt://HOST/SOURCE")
                            .desired_width(ui.available_width() - 68.0),
                    );
                    if ui.button(self.text("Assign", "割当")).clicked() {
                        actions.push(Action::AssignAuto(self.url_input.clone()));
                    }
                });
                ui.add_space(8.0);

                if let Some(selected) = self.selected
                    && let Some(pane) = layout::pane_snapshot(&self.history.current, selected)
                {
                    ui.group(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} #{selected}",
                                self.text("Selected pane", "選択中のペイン")
                            ))
                            .strong(),
                        );
                        ui.horizontal(|ui| {
                            ui.label(self.text("Label", "ラベル"));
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
                        ui.horizontal(|ui| {
                            ui.label(self.text("Picture", "映像"));
                            if ui
                                .selectable_label(pane.fit == MultiviewerFit::Fit, "Fit")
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
                                .selectable_label(pane.fit == MultiviewerFit::Fill, "Fill")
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
                        if let Some(url) = pane.url.as_ref() {
                            ui.label(RichText::new(url).small().monospace());
                            if let Some(entry) = self.sources.get(url) {
                                ui.label(self.status_text(entry));
                                if entry.error.is_some()
                                    && ui.button(self.text("Retry now", "今すぐ再試行")).clicked()
                                {
                                    actions.push(Action::Retry(url.clone()));
                                }
                            }
                        } else {
                            ui.label(RichText::new(self.text("No source", "ソースなし")).weak());
                        }
                    });
                    ui.add_space(8.0);
                }

                ui.separator();
                ui.label(RichText::new(self.text("Discovered on LAN", "LAN で検出")).strong());
                if self.discovered.is_empty() {
                    ui.label(
                        RichText::new(self.text(
                            "Searching for OMT sources…",
                            "OMT ソースを検索しています…",
                        ))
                        .weak(),
                    );
                }
                egui::ScrollArea::vertical()
                    .id_salt("mv-discovered")
                    .max_height(260.0)
                    .show(ui, |ui| {
                        let discovered = self.discovered.clone();
                        for source in &discovered {
                            ui.horizontal_wrapped(|ui| {
                                let response = ui
                                    .add(
                                        egui::Label::new(RichText::new(&source.name))
                                            .sense(Sense::drag()),
                                    )
                                    .on_hover_text(&source.url);
                                if response.drag_started() {
                                    self.drag_source = Some(source.url.clone());
                                }
                                if ui.small_button(self.text("Assign", "割当")).clicked() {
                                    actions.push(Action::AssignAuto(source.url.clone()));
                                }
                                ui.label(
                                    RichText::new(format!("{} · {}", source.host, source.url))
                                        .small()
                                        .weak(),
                                );
                            });
                        }
                    });
                ui.add_space(6.0);
                ui.separator();
                ui.label(RichText::new(self.text("Receiving", "受信中")).strong());
                let entries: Vec<(String, String, String, String)> = self
                    .sources
                    .iter()
                    .map(|(url, entry)| {
                        let counters = entry.shared.counters();
                        (
                            url.clone(),
                            self.status_text(entry).to_string(),
                            entry
                                .texture
                                .as_ref()
                                .map(|texture| {
                                    format!("{}×{}", texture.frame.width, texture.frame.height)
                                })
                                .unwrap_or_else(|| "—".to_string()),
                            format!(
                                "rx {} · replaced {}",
                                counters.frames_received, counters.frames_replaced
                            ),
                        )
                    })
                    .collect();
                if entries.is_empty() {
                    ui.label(RichText::new(self.text("No active receivers", "受信中のソースなし")).weak());
                }
                for (url, status, size, counters) in entries {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(url).small().monospace());
                        ui.label(RichText::new(status).small());
                        ui.label(RichText::new(size).small().weak());
                        ui.label(RichText::new(counters).small().weak());
                    });
                }
                ui.add_space(8.0);
                if let Some(notice) = self.notice.as_ref() {
                    ui.separator();
                    ui.colored_label(Color32::from_rgb(255, 170, 80), notice);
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
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(Color32::from_gray(10)))
            .show(root_ui, |ui| {
                let canvas = ui.available_rect_before_wrap();
                ui.allocate_rect(canvas, Sense::hover());
                let (mut pane_geoms, mut handles) = layout::geometry(&self.history.current, canvas);
                if let Some(focus) = self.focus {
                    if let Some(pane) = pane_geoms.iter_mut().find(|pane| pane.id == focus) {
                        pane.rect = canvas;
                        pane_geoms.retain(|pane| pane.id == focus);
                        handles.clear();
                    } else {
                        self.focus = None;
                    }
                }

                let painter = ui.painter_at(canvas);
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
                        actions.push(Action::Select(geometry.id));
                    }
                    if response.double_clicked() {
                        if self.focus == Some(geometry.id) {
                            self.focus = None;
                        } else {
                            actions.push(Action::Select(geometry.id));
                            actions.push(Action::Focus(geometry.id));
                        }
                    }
                    // Right-click a pane for the same split/merge actions as
                    // the toolbar, without having to move the selection first.
                    response.context_menu(|ui| {
                        ui.label(RichText::new(format!("#{}", geometry.id)).strong());
                        if ui.button(self.text("Split ↔", "左右に分割")).clicked() {
                            actions.push(Action::Select(geometry.id));
                            actions.push(Action::Split(MultiviewerAxis::Columns));
                            ui.close();
                        }
                        if ui.button(self.text("Split ↕", "上下に分割")).clicked() {
                            actions.push(Action::Select(geometry.id));
                            actions.push(Action::Split(MultiviewerAxis::Rows));
                            ui.close();
                        }
                        if ui
                            .button(self.text("Remove pane", "ペインを削除"))
                            .clicked()
                        {
                            actions.push(Action::Select(geometry.id));
                            actions.push(Action::RemovePane);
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
                        self.selected = Some(geometry.id);
                    }
                }

                for (index, handle) in handles.iter().enumerate() {
                    let response = ui.interact(
                        handle.hit_rect,
                        ui.scope_id().with(("mv-handle", index)),
                        Sense::drag(),
                    );
                    let cursor = match handle.axis {
                        MultiviewerAxis::Columns => CursorIcon::ResizeHorizontal,
                        MultiviewerAxis::Rows => CursorIcon::ResizeVertical,
                    };
                    if response.hovered() || response.dragged() {
                        ctx.set_cursor_icon(cursor);
                    }
                    if response.drag_started() {
                        self.history.checkpoint();
                        self.drag_handle = Some(HandleDrag {
                            path: handle.path.clone(),
                            node_rect: handle.node_rect,
                            axis: handle.axis,
                            start_ratio: handle.ratio,
                            moved: false,
                        });
                    }
                    if response.dragged()
                        && let Some(drag) = self.drag_handle.as_mut()
                        && drag.path == handle.path
                        && let Some(total_delta) = response.total_drag_delta()
                    {
                        // `drag_delta()` is only this frame's movement. Using it
                        // here would recompute the ratio from `start_ratio` every
                        // frame, so the divider would snap back instead of
                        // following the pointer. The total delta is measured
                        // from the start of this drag.
                        let extent = match drag.axis {
                            MultiviewerAxis::Columns => drag.node_rect.width(),
                            MultiviewerAxis::Rows => drag.node_rect.height(),
                        };
                        let delta_axis = match drag.axis {
                            MultiviewerAxis::Columns => total_delta.x,
                            MultiviewerAxis::Rows => total_delta.y,
                        };
                        if extent > 1.0 && delta_axis.abs() > 0.01 {
                            let (lo, hi) = layout::ratio_bounds(
                                &self.history.current,
                                &drag.path,
                                extent,
                                MIN_PANE_EXTENT,
                            )
                            .unwrap_or((0.01, 0.99));
                            let value = (drag.start_ratio + delta_axis / extent).clamp(lo, hi);
                            if layout::set_ratio(&mut self.history.current, &drag.path, value) {
                                drag.moved = true;
                            }
                        }
                    }
                    if response.drag_stopped()
                        && self
                            .drag_handle
                            .as_ref()
                            .is_some_and(|drag| drag.path == handle.path)
                    {
                        let moved = self.drag_handle.as_ref().is_some_and(|drag| drag.moved);
                        self.drag_handle = None;
                        if moved {
                            self.changed();
                        } else {
                            self.history.discard_noop_checkpoint();
                        }
                    }
                    // Always show a quiet divider so the resize handles are
                    // discoverable even when the adjacent panes have the same
                    // background; highlight it while hovered or dragged.
                    let (start, end) = match handle.axis {
                        MultiviewerAxis::Columns => {
                            let x =
                                handle.node_rect.left() + handle.node_rect.width() * handle.ratio;
                            (
                                Pos2::new(x, handle.node_rect.top()),
                                Pos2::new(x, handle.node_rect.bottom()),
                            )
                        }
                        MultiviewerAxis::Rows => {
                            let y =
                                handle.node_rect.top() + handle.node_rect.height() * handle.ratio;
                            (
                                Pos2::new(handle.node_rect.left(), y),
                                Pos2::new(handle.node_rect.right(), y),
                            )
                        }
                    };
                    painter.line_segment([start, end], Stroke::new(1.0, Color32::from_gray(70)));
                    if response.hovered() || response.dragged() {
                        painter.line_segment(
                            [start, end],
                            Stroke::new(2.0, Color32::from_rgb(90, 170, 255)),
                        );
                    }
                }

                if self.focus.is_some() {
                    painter.text(
                        canvas.right_top() + Vec2::new(-12.0, 12.0),
                        Align2::RIGHT_TOP,
                        "Esc",
                        FontId::monospace(12.0),
                        Color32::from_white_alpha(160),
                    );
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

    fn draw_pane(
        &self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        geometry: &PaneGeometry,
        pane: &MultiviewerPane,
    ) {
        let rect = geometry.rect;
        painter.rect_filled(rect, CornerRadius::ZERO, Color32::from_gray(8));
        // The footer strip is chrome drawn over the pane. Fit/Fill must use the
        // area above it, otherwise the picture is centred on the full pane and
        // its bottom letterbox disappears behind the footer (top-heavy bars).
        let show_bar = rect.height() >= 28.0 && rect.width() >= 54.0;
        let content = if show_bar {
            Rect::from_min_max(
                rect.min,
                Pos2::new(rect.right(), (rect.bottom() - 25.0).max(rect.top())),
            )
        } else {
            rect
        };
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
                let (target, uv) = picture_rect(content, source_size, pane.fit);
                painter.image(texture.texture_id, target, uv, Color32::WHITE);
                has_fresh_video = entry
                    .last_frame_at
                    .is_some_and(|at| at.elapsed() <= FRAME_STALE_AFTER);
            }
        }

        if !has_fresh_video {
            let (status, detail) = match entry {
                None => (self.text("No source", "ソースなし").to_string(), None),
                Some(entry) => {
                    let status = self.status_text(entry);
                    let detail = entry.error.clone();
                    (status, detail)
                }
            };
            let center = content.center();
            if content.height() > 46.0 && content.width() > 80.0 {
                painter.text(
                    center - Vec2::new(0.0, 8.0),
                    Align2::CENTER_CENTER,
                    status,
                    FontId::proportional(14.0),
                    Color32::from_gray(205),
                );
                if let Some(detail) = detail {
                    let short: String = detail.chars().take(100).collect();
                    painter.text(
                        center + Vec2::new(0.0, 12.0),
                        Align2::CENTER_CENTER,
                        short,
                        FontId::proportional(11.0),
                        Color32::from_rgb(255, 170, 90),
                    );
                }
            }
        } else if entry.is_some_and(|entry| entry.state != SessionState::Connected) {
            painter.rect_filled(content, CornerRadius::ZERO, Color32::from_black_alpha(115));
            painter.text(
                content.center(),
                Align2::CENTER_CENTER,
                entry
                    .map(|entry| self.status_text(entry))
                    .unwrap_or_default(),
                FontId::proportional(13.0),
                Color32::WHITE,
            );
        }

        if show_bar {
            let bar = Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - 25.0), rect.max);
            painter.rect_filled(bar, CornerRadius::ZERO, Color32::from_black_alpha(185));
            let label = if !pane.label.is_empty() {
                pane.label.clone()
            } else if let Some(url) = pane.url.as_ref() {
                url.rsplit('/').next().unwrap_or(url).to_string()
            } else {
                self.text("Empty", "空き").to_string()
            };
            painter.text(
                Pos2::new(bar.left() + 7.0, bar.center().y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(12.0),
                Color32::from_gray(235),
            );
            if has_fresh_video
                && self.show_meters
                && rect.width() >= 150.0
                && let Some(entry) = entry
            {
                draw_meter(painter, bar, entry.shared.audio_levels());
            }
        }
        if self.selected == Some(pane.id) {
            painter.rect_stroke(
                rect,
                CornerRadius::ZERO,
                Stroke::new(2.0, Color32::from_rgb(80, 165, 255)),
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
            if let Some((axis, after)) = layout::edge_drop_axis(target.rect, pointer) {
                if layout::panes(&self.history.current).len() >= 64 {
                    self.notice = Some(
                        self.text(
                            "A layout can contain at most 64 panes.",
                            "1 つのレイアウトに置けるペインは 64 個までです。",
                        )
                        .to_string(),
                    );
                    return;
                }
                let new_id = layout::next_pane_id(&self.history.current);
                let mut next = self.history.current.clone();
                if layout::split_pane(&mut next, target.id, axis, new_id) {
                    // A split always inserts the empty pane as the second child;
                    // dropping before the target swaps the two contents.
                    if !after {
                        layout::swap_panes(&mut next, target.id, new_id);
                    }
                    layout::update_pane(&mut next, new_id, |current, label, _| {
                        *current = Some(url.clone());
                        if label.is_empty() {
                            *label = url
                                .rsplit('/')
                                .next()
                                .filter(|part| !part.is_empty())
                                .unwrap_or("OMT")
                                .to_string();
                        }
                    });
                    self.history.replace(next);
                    self.selected = Some(new_id);
                    self.changed();
                }
            } else {
                self.assign_source(target.id, url);
            }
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
}

impl eframe::App for MultiviewerApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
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

fn picture_rect(pane: Rect, source: Vec2, fit: MultiviewerFit) -> (Rect, Rect) {
    let pane_aspect = (pane.width() / pane.height().max(1.0)).max(0.001);
    let source_aspect = (source.x / source.y.max(1.0)).max(0.001);
    match fit {
        MultiviewerFit::Fit => {
            let (width, height) = if source_aspect > pane_aspect {
                (pane.width(), pane.width() / source_aspect)
            } else {
                (pane.height() * source_aspect, pane.height())
            };
            let target = Rect::from_center_size(pane.center(), Vec2::new(width, height));
            (target, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)))
        }
        MultiviewerFit::Fill => {
            let (u0, v0, u1, v1) = if source_aspect > pane_aspect {
                let width = pane_aspect / source_aspect;
                ((1.0 - width) / 2.0, 0.0, (1.0 + width) / 2.0, 1.0)
            } else {
                let height = source_aspect / pane_aspect;
                (0.0, (1.0 - height) / 2.0, 1.0, (1.0 + height) / 2.0)
            };
            (
                pane,
                Rect::from_min_max(Pos2::new(u0, v0), Pos2::new(u1, v1)),
            )
        }
    }
}

fn draw_meter(painter: &egui::Painter, bar: Rect, levels: AudioLevels) {
    if levels.channels == 0 {
        return;
    }
    let meter_w = (bar.width() * 0.24).clamp(44.0, 110.0);
    let right = bar.right() - 7.0;
    let left = right - meter_w;
    for (index, peak) in [levels.peak_l, levels.peak_r].into_iter().enumerate() {
        let y = bar.top() + 6.0 + index as f32 * 6.0;
        let track = Rect::from_min_size(Pos2::new(left, y), Vec2::new(meter_w, 3.0));
        painter.rect_filled(track, CornerRadius::ZERO, Color32::from_gray(70));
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
            painter.rect_filled(fill, CornerRadius::ZERO, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_letterboxes_without_cropping() {
        let pane = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 300.0));
        let (target, uv) = picture_rect(pane, Vec2::new(1920.0, 1080.0), MultiviewerFit::Fit);
        assert!((target.width() - 400.0).abs() < 0.01);
        assert!((target.height() - 225.0).abs() < 0.01);
        assert!((target.center().y - 150.0).abs() < 0.01);
        assert_eq!(uv, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)));
    }

    #[test]
    fn fill_crops_wide_source_at_the_sides() {
        let pane = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 300.0));
        let (target, uv) = picture_rect(pane, Vec2::new(1920.0, 1080.0), MultiviewerFit::Fill);
        assert_eq!(target, pane);
        assert!(uv.left() > 0.0 && uv.right() < 1.0);
        assert!((uv.width() / uv.height() - (4.0 / 3.0) / (16.0 / 9.0)).abs() < 0.001);
    }
}
