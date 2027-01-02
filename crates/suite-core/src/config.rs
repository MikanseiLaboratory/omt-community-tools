//! Persistent suite and per-app configuration.

use std::fs;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::i18n::Language;
use crate::theme::ThemePreference;

/// Errors related to config IO.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// Config directory could not be resolved.
    #[error("could not resolve config directory")]
    NoConfigDir,
    /// Underlying IO failure.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// JSON serialize/deserialize failure.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    /// A configuration file is structurally valid JSON but violates its schema.
    #[error("{0}")]
    Invalid(String),
}

/// Current schema version for `multiviewer.json`.
pub const MULTIVIEWER_SCHEMA_VERSION: u32 = 1;

/// Direction of a split in the multiviewer layout tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MultiviewerAxis {
    /// The two children are side by side (a vertical divider).
    Columns,
    /// The two children are stacked (a horizontal divider).
    Rows,
}

/// How a source picture is fitted into its pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum MultiviewerFit {
    /// Preserve the whole picture and letterbox/pillarbox as needed.
    #[default]
    Fit,
    /// Preserve the aspect ratio and crop the overflowing edges.
    Fill,
}

/// One visible pane in a multiviewer layout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MultiviewerPane {
    /// Stable identifier used by selection, undo and rendering.
    pub id: u64,
    /// Assigned `omt://` source URL, if any.
    #[serde(default)]
    pub url: Option<String>,
    /// Operator-facing label.
    #[serde(default)]
    pub label: String,
    /// Picture fitting mode.
    #[serde(default)]
    pub fit: MultiviewerFit,
}

impl MultiviewerPane {
    /// An empty pane with the given stable id.
    pub fn empty(id: u64) -> Self {
        Self {
            id,
            url: None,
            label: String::new(),
            fit: MultiviewerFit::Fit,
        }
    }
}

/// A guillotine split tree. Leaves are panes and always tile the canvas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum MultiviewerLayout {
    /// A single source pane.
    Pane {
        /// Stable pane identifier.
        id: u64,
        /// Assigned source URL.
        #[serde(default)]
        url: Option<String>,
        /// Operator-facing label.
        #[serde(default)]
        label: String,
        /// Picture fitting mode.
        #[serde(default)]
        fit: MultiviewerFit,
    },
    /// Two child layouts sharing an axis.
    ///
    /// The split position is not stored: every pane is a fixed 16:9 tile, so
    /// the ratio of each split follows from the shape of its two subtrees.
    Split {
        /// Split direction.
        axis: MultiviewerAxis,
        /// First (left or top) child.
        first: Box<MultiviewerLayout>,
        /// Second (right or bottom) child.
        second: Box<MultiviewerLayout>,
    },
}

impl MultiviewerLayout {
    /// Build the default 2×2 empty layout.
    pub fn default_grid() -> Self {
        let top = Self::Split {
            axis: MultiviewerAxis::Columns,
            first: Box::new(Self::pane(1)),
            second: Box::new(Self::pane(2)),
        };
        let bottom = Self::Split {
            axis: MultiviewerAxis::Columns,
            first: Box::new(Self::pane(3)),
            second: Box::new(Self::pane(4)),
        };
        Self::Split {
            axis: MultiviewerAxis::Rows,
            first: Box::new(top),
            second: Box::new(bottom),
        }
    }

    fn pane(id: u64) -> Self {
        Self::Pane {
            id,
            url: None,
            label: String::new(),
            fit: MultiviewerFit::Fit,
        }
    }

    /// Validate structural invariants that rendering and persistence rely on.
    pub fn validate(&self) -> Result<(), String> {
        let mut ids = std::collections::BTreeSet::new();
        let mut urls = std::collections::BTreeSet::new();
        let mut panes = 0_usize;
        self.validate_node(&mut ids, &mut urls, &mut panes)?;
        if panes == 0 {
            return Err("layout contains no panes".into());
        }
        if panes > 64 {
            return Err(format!("layout has {panes} panes; the limit is 64"));
        }
        if urls.len() > 32 {
            return Err(format!(
                "layout references {} unique sources; the limit is 32",
                urls.len()
            ));
        }
        Ok(())
    }

    fn validate_node(
        &self,
        ids: &mut std::collections::BTreeSet<u64>,
        urls: &mut std::collections::BTreeSet<String>,
        panes: &mut usize,
    ) -> Result<(), String> {
        match self {
            Self::Pane { id, url, label, .. } => {
                *panes += 1;
                if *id == 0 || !ids.insert(*id) {
                    return Err(format!("pane id {id} is invalid or duplicated"));
                }
                if label.chars().count() > 256 {
                    return Err(format!("pane {id} label is longer than 256 characters"));
                }
                if let Some(url) = url {
                    let url = url.trim();
                    if url.is_empty() || !url.starts_with("omt://") {
                        return Err(format!("pane {id} has an invalid OMT URL"));
                    }
                    urls.insert(url.to_string());
                }
            }
            Self::Split { first, second, .. } => {
                first.validate_node(ids, urls, panes)?;
                second.validate_node(ids, urls, panes)?;
            }
        }
        Ok(())
    }
}

/// Multiviewer layout and display preferences (`multiviewer.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MultiviewerConfig {
    /// Schema version.
    pub schema_version: u32,
    /// Root of the split tree.
    pub layout: MultiviewerLayout,
    /// Show audio peak meters on panes.
    pub show_meters: bool,
}

impl Default for MultiviewerConfig {
    fn default() -> Self {
        Self {
            schema_version: MULTIVIEWER_SCHEMA_VERSION,
            layout: MultiviewerLayout::default_grid(),
            show_meters: true,
        }
    }
}

/// Shared suite preferences (language / theme).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SuiteConfig {
    /// UI language.
    pub language: Language,
    /// Theme preference.
    pub theme: ThemePreference,
    /// Schema version.
    pub schema_version: u32,
}

impl Default for SuiteConfig {
    fn default() -> Self {
        Self {
            language: Language::default(),
            theme: ThemePreference::default(),
            schema_version: 1,
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_side_panel_w() -> u32 {
    360
}

fn default_sidebar_w() -> u32 {
    300
}

fn default_stats_w() -> u32 {
    280
}

fn default_log_h() -> u32 {
    180
}

/// Encoding quality stored in Test Patterns preferences.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum TestPatternsQuality {
    /// Low quality.
    Low,
    /// Medium / standard quality.
    #[default]
    Medium,
    /// High quality.
    High,
}

/// Test Patterns tool preferences (`test-patterns.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TestPatternsConfig {
    /// Schema version.
    pub schema_version: u32,
    /// User-registered still-image paths (loaded at startup).
    pub custom_images: Vec<PathBuf>,
    /// Prefetched video frames for paced OMT send (1..=16, default 3).
    pub frame_buffer_frames: u32,
    /// Discoverable OMT source name.
    pub name: String,
    /// Output width in pixels.
    pub width: i32,
    /// Output height in pixels.
    pub height: i32,
    /// Frame rate numerator.
    pub fps_n: i32,
    /// Frame rate denominator.
    pub fps_d: i32,
    /// Encoding quality.
    pub quality: TestPatternsQuality,
    /// Whether pattern / image scroll animation is enabled.
    pub animate: bool,
    /// Horizontal scroll speed percent (−200..=200).
    pub anim_speed_h_pct: i32,
    /// Vertical scroll speed percent (−200..=200).
    pub anim_speed_v_pct: i32,
    /// Tone frequency in Hz; `0` means mute.
    pub tone_hz: f32,
    /// Tone peak level in dBFS.
    pub level_dbfs: f32,
    /// Right side-panel width in logical pixels.
    #[serde(default = "default_side_panel_w")]
    pub side_panel_w: u32,
    /// Whether the statistics group is expanded.
    #[serde(default = "default_true")]
    pub stats_open: bool,
    /// Whether the settings group is expanded.
    #[serde(default = "default_true")]
    pub settings_open: bool,
}

impl Default for TestPatternsConfig {
    fn default() -> Self {
        Self {
            schema_version: 1,
            custom_images: Vec::new(),
            frame_buffer_frames: 3,
            name: "Test Pattern".into(),
            width: 1920,
            height: 1080,
            fps_n: 30_000,
            fps_d: 1_001,
            quality: TestPatternsQuality::Medium,
            animate: true,
            anim_speed_h_pct: 100,
            anim_speed_v_pct: 100,
            tone_hz: 1000.0,
            level_dbfs: -20.0,
            side_panel_w: default_side_panel_w(),
            stats_open: true,
            settings_open: true,
        }
    }
}

impl TestPatternsConfig {
    /// Clamp user-facing values into ranges the Test Patterns UI accepts.
    pub fn sanitized(mut self) -> Self {
        let trimmed = self.name.trim();
        self.name = if trimmed.is_empty() {
            "Test Pattern".into()
        } else {
            let mut name = trimmed.to_string();
            while name.len() > 64 {
                name.pop();
            }
            name
        };
        let width = self.width.clamp(64, 7680);
        self.width = width - (width % 2);
        self.height = self.height.clamp(64, 4320);
        self.fps_n = self.fps_n.max(1);
        self.fps_d = self.fps_d.max(1);
        self.frame_buffer_frames = self.frame_buffer_frames.clamp(1, 16);
        self.anim_speed_h_pct = self.anim_speed_h_pct.clamp(-200, 200);
        self.anim_speed_v_pct = self.anim_speed_v_pct.clamp(-200, 200);
        if self.tone_hz < 0.0 {
            self.tone_hz = 0.0;
        }
        self.level_dbfs = self.level_dbfs.clamp(-120.0, 0.0);
        if self.side_panel_w == 0 {
            self.side_panel_w = default_side_panel_w();
        } else {
            self.side_panel_w = self.side_panel_w.clamp(240, 520);
        }
        self
    }
}

/// Studio Monitor playout gate stored in preferences.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PlayoutMode {
    /// Hold packets until their timestamps meet the media clock.
    #[default]
    Synced,
    /// Present video and audio as they arrive, without timestamp sync.
    Immediate,
}

/// VMX video decode backend stored in Studio Monitor preferences.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum VideoDecodePath {
    /// SIMD CPU decode to BGRA.
    #[default]
    Cpu,
    /// GPU IDCT + color convert on the eframe wgpu device.
    Gpu,
}

/// Reference to a display chosen for the Studio Monitor clean feed output.
///
/// The `index` follows winit's `available_monitors()` order (the order the
/// clean-feed viewport expects). The `name` is kept so the display can be
/// found again when the OS reorders or adds monitors between runs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OutputDisplayRef {
    /// Zero-based index in `available_monitors()` order.
    pub index: u32,
    /// Monitor name reported by the OS, if known.
    pub name: Option<String>,
}

/// Optional overlays drawn on the Studio Monitor clean feed output.
///
/// Everything is off by default so the output stays a clean picture.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OutputOverlays {
    /// Vertical audio level meter.
    pub vu: bool,
    /// Action / title safe guides.
    pub safe_area: bool,
    /// Program tally border and `PGM` badge.
    pub tally: bool,
    /// Connection / stall warning pill.
    pub warnings: bool,
}

/// Studio Monitor clean feed output preferences.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OutputConfig {
    /// Preferred output display. `None` picks the first display that is not
    /// the one running Studio Monitor.
    pub display: Option<OutputDisplayRef>,
    /// Which overlays to draw on the output window.
    pub overlays: OutputOverlays,
    /// Draw the mouse cursor on the clean feed window.
    pub show_cursor: bool,
    /// Keep the clean feed window above other windows.
    pub always_on_top: bool,
}

impl Default for OutputConfig {
    fn default() -> Self {
        Self {
            display: None,
            overlays: OutputOverlays::default(),
            show_cursor: false,
            always_on_top: true,
        }
    }
}

/// Studio Monitor tool preferences (`studio-monitor.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StudioMonitorConfig {
    /// Schema version.
    pub schema_version: u32,
    /// Left sources sidebar width in logical pixels.
    #[serde(default = "default_sidebar_w")]
    pub sidebar_w: u32,
    /// Right statistics panel width in logical pixels.
    #[serde(default = "default_stats_w")]
    pub stats_w: u32,
    /// Bottom log panel height in logical pixels.
    #[serde(default = "default_log_h")]
    pub log_h: u32,
    /// Whether the video statistics group is expanded.
    #[serde(default = "default_true")]
    pub stats_video_open: bool,
    /// Whether the audio statistics group is expanded.
    #[serde(default = "default_true")]
    pub stats_audio_open: bool,
    /// Whether the source-info group is expanded.
    #[serde(default = "default_true")]
    pub stats_source_open: bool,
    /// VMX decode backend (`cpu` or `gpu`).
    #[serde(default)]
    pub video_decode: VideoDecodePath,
    /// `synced` waits on timestamps. `immediate` presents packets on arrival.
    #[serde(default)]
    pub playout_mode: PlayoutMode,
    /// Clean feed output display and overlay preferences.
    #[serde(default)]
    pub output: OutputConfig,
}

impl Default for StudioMonitorConfig {
    fn default() -> Self {
        Self {
            schema_version: 1,
            sidebar_w: default_sidebar_w(),
            stats_w: default_stats_w(),
            log_h: default_log_h(),
            stats_video_open: true,
            stats_audio_open: true,
            stats_source_open: true,
            video_decode: VideoDecodePath::Cpu,
            playout_mode: PlayoutMode::Synced,
            output: OutputConfig::default(),
        }
    }
}

/// Launcher preferences (`launcher.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LauncherConfig {
    /// Schema version.
    pub schema_version: u32,
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self { schema_version: 1 }
    }
}

/// Discovery Server GUI preferences (`discovery-server.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DiscoveryServerConfig {
    /// Schema version.
    pub schema_version: u32,
    /// Listen address (`::` = dual-stack any, matching the official app).
    pub bind: String,
    /// Listen port (default 6399).
    pub port: u16,
}

impl Default for DiscoveryServerConfig {
    fn default() -> Self {
        Self {
            schema_version: 1,
            bind: "::".into(),
            port: 6399,
        }
    }
}

impl DiscoveryServerConfig {
    /// Clamp bind/port into values the GUI and CLI accept.
    pub fn sanitized(mut self) -> Self {
        let trimmed = self.bind.trim();
        self.bind = if trimmed.is_empty() {
            "::".into()
        } else {
            trimmed.to_string()
        };
        if self.port == 0 {
            self.port = 6399;
        }
        self
    }
}

/// Resolve the suite config directory.
pub fn config_dir() -> Result<PathBuf, ConfigError> {
    let dirs = ProjectDirs::from("lab", "Mikansei", "OMT Tools").ok_or(ConfigError::NoConfigDir)?;
    Ok(dirs.config_dir().to_path_buf())
}

/// Path to the shared suite config (`suite.json`).
pub fn config_path() -> Result<PathBuf, ConfigError> {
    Ok(config_dir()?.join("suite.json"))
}

/// Path to a per-app config file (`{app_id}.json`).
pub fn app_config_path(app_id: &str) -> Result<PathBuf, ConfigError> {
    Ok(config_dir()?.join(format!("{app_id}.json")))
}

/// Load shared suite config.
pub fn load_config() -> Result<SuiteConfig, ConfigError> {
    load_json_file(&config_path()?)
}

/// Persist shared suite config.
pub fn save_config(cfg: &SuiteConfig) -> Result<(), ConfigError> {
    save_json_file(&config_path()?, cfg)
}

/// Load Test Patterns preferences.
pub fn load_test_patterns_config() -> Result<TestPatternsConfig, ConfigError> {
    load_json_file(&app_config_path("test-patterns")?)
}

/// Persist Test Patterns preferences.
pub fn save_test_patterns_config(cfg: &TestPatternsConfig) -> Result<(), ConfigError> {
    save_json_file(&app_config_path("test-patterns")?, cfg)
}

/// Load Studio Monitor preferences.
pub fn load_studio_monitor_config() -> Result<StudioMonitorConfig, ConfigError> {
    load_json_file(&app_config_path("studio-monitor")?)
}

/// Persist Studio Monitor preferences.
pub fn save_studio_monitor_config(cfg: &StudioMonitorConfig) -> Result<(), ConfigError> {
    save_json_file(&app_config_path("studio-monitor")?, cfg)
}

/// Load Launcher preferences.
pub fn load_launcher_config() -> Result<LauncherConfig, ConfigError> {
    load_json_file(&app_config_path("launcher")?)
}

/// Persist Launcher preferences.
pub fn save_launcher_config(cfg: &LauncherConfig) -> Result<(), ConfigError> {
    save_json_file(&app_config_path("launcher")?, cfg)
}

/// Load Discovery Server GUI preferences.
pub fn load_discovery_server_config() -> Result<DiscoveryServerConfig, ConfigError> {
    load_json_file(&app_config_path("discovery-server")?)
}

/// Persist Discovery Server GUI preferences.
pub fn save_discovery_server_config(cfg: &DiscoveryServerConfig) -> Result<(), ConfigError> {
    save_json_file(&app_config_path("discovery-server")?, cfg)
}

/// Load Multiviewer preferences.
pub fn load_multiviewer_config() -> Result<MultiviewerConfig, ConfigError> {
    let cfg: MultiviewerConfig = load_json_file(&app_config_path("multiviewer")?)?;
    if cfg.schema_version != MULTIVIEWER_SCHEMA_VERSION {
        return Err(ConfigError::Invalid(format!(
            "multiviewer.json schema {} is not supported (expected {})",
            cfg.schema_version, MULTIVIEWER_SCHEMA_VERSION
        )));
    }
    cfg.layout.validate().map_err(ConfigError::Invalid)?;
    Ok(cfg)
}

/// Persist Multiviewer preferences without leaving a partial file on failure.
pub fn save_multiviewer_config(cfg: &MultiviewerConfig) -> Result<(), ConfigError> {
    if cfg.schema_version != MULTIVIEWER_SCHEMA_VERSION {
        return Err(ConfigError::Invalid(format!(
            "refusing to write unsupported multiviewer schema {}",
            cfg.schema_version
        )));
    }
    cfg.layout.validate().map_err(ConfigError::Invalid)?;
    let path = app_config_path("multiviewer")?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(cfg)?;
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, json)?;
    if path.exists() {
        fs::remove_file(&path)?;
    }
    fs::rename(&temporary, &path)?;
    Ok(())
}

fn load_json_file<T: DeserializeOwned + Default>(path: &Path) -> Result<T, ConfigError> {
    if !path.exists() {
        return Ok(T::default());
    }
    let raw = fs::read_to_string(path)?;
    Ok(serde_json::from_str(&raw)?)
}

fn save_json_file<T: Serialize>(path: &Path, value: &T) -> Result<(), ConfigError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(value)?;
    fs::write(path, json)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_suite_defaults() {
        let cfg = SuiteConfig::default();
        let json = serde_json::to_string(&cfg).unwrap();
        let parsed: SuiteConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(cfg, parsed);
        assert_eq!(parsed.schema_version, 1);
    }

    #[test]
    fn roundtrip_custom_images() {
        let cfg = TestPatternsConfig {
            custom_images: vec![PathBuf::from("C:/images/bars.png")],
            frame_buffer_frames: 5,
            name: "Cam A".into(),
            width: 1280,
            height: 720,
            fps_n: 60,
            fps_d: 1,
            quality: TestPatternsQuality::High,
            animate: false,
            anim_speed_h_pct: 50,
            anim_speed_v_pct: -20,
            tone_hz: 440.0,
            level_dbfs: -6.0,
            side_panel_w: 400,
            stats_open: false,
            settings_open: false,
            ..Default::default()
        };
        let json = serde_json::to_string(&cfg).unwrap();
        let parsed: TestPatternsConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.custom_images.len(), 1);
        assert_eq!(parsed.custom_images[0], PathBuf::from("C:/images/bars.png"));
        assert_eq!(parsed.frame_buffer_frames, 5);
        assert_eq!(parsed.name, "Cam A");
        assert_eq!(parsed.width, 1280);
        assert_eq!(parsed.height, 720);
        assert_eq!(parsed.fps_n, 60);
        assert_eq!(parsed.fps_d, 1);
        assert_eq!(parsed.quality, TestPatternsQuality::High);
        assert!(!parsed.animate);
        assert_eq!(parsed.anim_speed_h_pct, 50);
        assert_eq!(parsed.anim_speed_v_pct, -20);
        assert!((parsed.tone_hz - 440.0).abs() < f32::EPSILON);
        assert!((parsed.level_dbfs + 6.0).abs() < f32::EPSILON);
        assert_eq!(parsed.side_panel_w, 400);
        assert!(!parsed.stats_open);
        assert!(!parsed.settings_open);
    }

    #[test]
    fn legacy_test_patterns_json_defaults_new_fields() {
        let parsed: TestPatternsConfig =
            serde_json::from_str(r#"{"schema_version":1,"custom_images":[]}"#).unwrap();
        assert_eq!(parsed.frame_buffer_frames, 3);
        assert_eq!(parsed.name, "Test Pattern");
        assert_eq!(parsed.width, 1920);
        assert_eq!(parsed.height, 1080);
        assert_eq!(parsed.fps_n, 30_000);
        assert_eq!(parsed.fps_d, 1_001);
        assert_eq!(parsed.quality, TestPatternsQuality::Medium);
        assert!(parsed.animate);
        assert_eq!(parsed.anim_speed_h_pct, 100);
        assert_eq!(parsed.anim_speed_v_pct, 100);
        assert!((parsed.tone_hz - 1000.0).abs() < f32::EPSILON);
        assert!((parsed.level_dbfs + 20.0).abs() < f32::EPSILON);
        assert_eq!(parsed.side_panel_w, 360);
        assert!(parsed.stats_open);
        assert!(parsed.settings_open);
    }

    #[test]
    fn sanitizes_out_of_range_test_patterns_values() {
        let parsed = TestPatternsConfig {
            name: "  ".into(),
            width: 1921,
            height: 10,
            fps_n: 0,
            fps_d: 0,
            anim_speed_h_pct: 999,
            anim_speed_v_pct: -999,
            tone_hz: -1.0,
            level_dbfs: 12.0,
            frame_buffer_frames: 99,
            ..Default::default()
        }
        .sanitized();
        assert_eq!(parsed.name, "Test Pattern");
        assert_eq!(parsed.width, 1920);
        assert_eq!(parsed.height, 64);
        assert_eq!(parsed.fps_n, 1);
        assert_eq!(parsed.fps_d, 1);
        assert_eq!(parsed.anim_speed_h_pct, 200);
        assert_eq!(parsed.anim_speed_v_pct, -200);
        assert!((parsed.tone_hz - 0.0).abs() < f32::EPSILON);
        assert!((parsed.level_dbfs - 0.0).abs() < f32::EPSILON);
        assert_eq!(parsed.frame_buffer_frames, 16);
    }

    #[test]
    fn legacy_studio_monitor_json_defaults_layout() {
        let parsed: StudioMonitorConfig = serde_json::from_str(r#"{"schema_version":1}"#).unwrap();
        assert_eq!(parsed.sidebar_w, 300);
        assert_eq!(parsed.stats_w, 280);
        assert_eq!(parsed.log_h, 180);
        assert!(parsed.stats_video_open);
        assert!(parsed.stats_audio_open);
        assert!(parsed.stats_source_open);
        assert_eq!(parsed.video_decode, VideoDecodePath::Cpu);
        assert_eq!(parsed.playout_mode, PlayoutMode::Synced);
        assert_eq!(parsed.output, OutputConfig::default());
        assert!(parsed.output.display.is_none());
        assert!(!parsed.output.overlays.vu);
        assert!(!parsed.output.overlays.safe_area);
        assert!(!parsed.output.overlays.tally);
        assert!(!parsed.output.overlays.warnings);
        assert!(!parsed.output.show_cursor);
        assert!(parsed.output.always_on_top);
    }

    #[test]
    fn roundtrip_studio_monitor_output() {
        let cfg = StudioMonitorConfig {
            output: OutputConfig {
                display: Some(OutputDisplayRef {
                    index: 1,
                    name: Some(r"\\.\DISPLAY2".into()),
                }),
                overlays: OutputOverlays {
                    vu: true,
                    safe_area: true,
                    tally: true,
                    warnings: true,
                },
                show_cursor: true,
                always_on_top: false,
            },
            ..Default::default()
        };
        let json = serde_json::to_string(&cfg).unwrap();
        let parsed: StudioMonitorConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.output, cfg.output);
        assert_eq!(parsed.output.display.as_ref().unwrap().index, 1);
        assert_eq!(
            parsed.output.display.as_ref().unwrap().name.as_deref(),
            Some(r"\\.\DISPLAY2")
        );
        assert!(parsed.output.overlays.vu);
        assert!(parsed.output.overlays.warnings);
        assert!(parsed.output.show_cursor);
        assert!(!parsed.output.always_on_top);
    }

    #[test]
    fn legacy_studio_monitor_output_partial_json_defaults() {
        // Only some keys present: the rest must fall back to the defaults
        // (automatic display, cursor hidden, always on top).
        let parsed: StudioMonitorConfig = serde_json::from_str(
            r#"{"schema_version":1,"output":{"overlays":{"vu":true},"show_cursor":true}}"#,
        )
        .unwrap();
        assert!(parsed.output.display.is_none());
        assert!(parsed.output.overlays.vu);
        assert!(!parsed.output.overlays.safe_area);
        assert!(!parsed.output.overlays.tally);
        assert!(!parsed.output.overlays.warnings);
        assert!(parsed.output.show_cursor);
        assert!(parsed.output.always_on_top);
    }

    #[test]
    fn app_config_paths() {
        let dir = config_dir().unwrap();
        assert_eq!(config_path().unwrap(), dir.join("suite.json"));
        assert_eq!(
            app_config_path("test-patterns").unwrap(),
            dir.join("test-patterns.json")
        );
        assert_eq!(
            app_config_path("studio-monitor").unwrap(),
            dir.join("studio-monitor.json")
        );
        assert_eq!(
            app_config_path("launcher").unwrap(),
            dir.join("launcher.json")
        );
        assert_eq!(
            app_config_path("discovery-server").unwrap(),
            dir.join("discovery-server.json")
        );
    }

    #[test]
    fn sanitizes_discovery_server_bind_and_port() {
        let parsed = DiscoveryServerConfig {
            bind: "  ".into(),
            port: 0,
            ..Default::default()
        }
        .sanitized();
        assert_eq!(parsed.bind, "::");
        assert_eq!(parsed.port, 6399);
    }

    #[test]
    fn multiviewer_default_roundtrips_and_validates() {
        let cfg = MultiviewerConfig::default();
        cfg.layout.validate().unwrap();
        let json = serde_json::to_string(&cfg).unwrap();
        let parsed: MultiviewerConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, cfg);
        assert_eq!(parsed.schema_version, MULTIVIEWER_SCHEMA_VERSION);
    }

    #[test]
    fn multiviewer_rejects_duplicate_ids() {
        let duplicate = MultiviewerLayout::Split {
            axis: MultiviewerAxis::Columns,
            first: Box::new(MultiviewerLayout::Pane {
                id: 1,
                url: None,
                label: String::new(),
                fit: MultiviewerFit::Fit,
            }),
            second: Box::new(MultiviewerLayout::Pane {
                id: 1,
                url: None,
                label: String::new(),
                fit: MultiviewerFit::Fit,
            }),
        };
        assert!(duplicate.validate().is_err());
    }

    #[test]
    fn multiviewer_ignores_legacy_split_ratios() {
        // Layouts written before tiles were fixed at 16:9 stored a `ratio` on
        // every split. The field is now derived from the tree shape, so old
        // files must still load (the value is simply ignored).
        let legacy = r#"{
            "schema_version": 1,
            "show_meters": true,
            "layout": {
                "kind": "split",
                "axis": "columns",
                "ratio": 0.25,
                "first": {"kind": "pane", "id": 1, "url": null, "label": "", "fit": "fit"},
                "second": {"kind": "pane", "id": 2, "url": null, "label": "", "fit": "fit"}
            }
        }"#;
        let parsed: MultiviewerConfig = serde_json::from_str(legacy).unwrap();
        parsed.layout.validate().unwrap();
        assert_eq!(
            parsed.layout,
            MultiviewerLayout::Split {
                axis: MultiviewerAxis::Columns,
                first: Box::new(MultiviewerLayout::Pane {
                    id: 1,
                    url: None,
                    label: String::new(),
                    fit: MultiviewerFit::Fit,
                }),
                second: Box::new(MultiviewerLayout::Pane {
                    id: 2,
                    url: None,
                    label: String::new(),
                    fit: MultiviewerFit::Fit,
                }),
            }
        );
    }

    #[test]
    fn multiviewer_rejects_non_omt_urls() {
        let bad = MultiviewerLayout::Pane {
            id: 1,
            url: Some("https://example.com/stream".into()),
            label: String::new(),
            fit: MultiviewerFit::Fit,
        };
        assert!(bad.validate().is_err());
    }
}
