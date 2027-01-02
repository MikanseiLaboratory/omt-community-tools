//! Localization helpers (Japanese / English).

use serde::{Deserialize, Serialize};
use std::str::FromStr;

/// Supported UI languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Language {
    /// English.
    #[default]
    #[serde(rename = "en", alias = "english")]
    English,
    /// Japanese.
    #[serde(rename = "ja", alias = "japanese", alias = "jp")]
    Japanese,
}

impl Language {
    /// Wire / env / CLI token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Japanese => "ja",
        }
    }

    /// Human-readable label in the language itself.
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Japanese => "日本語",
        }
    }
}

impl FromStr for Language {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "en" | "english" => Ok(Self::English),
            "ja" | "jp" | "japanese" => Ok(Self::Japanese),
            _ => Err(()),
        }
    }
}

impl std::fmt::Display for Language {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Translate a message key for the given language.
pub fn t(lang: Language, key: &str) -> &'static str {
    match (lang, key) {
        // Launcher
        (Language::English, "app.title") => "OMT Tools",
        (Language::Japanese, "app.title") => "OMT Tools",
        (Language::English, "launcher.subtitle") => "Open Media Transport production utilities",
        (Language::Japanese, "launcher.subtitle") => "Open Media Transport 配信用ユーティリティ",
        (Language::English, "docs") => "Docs & Guides",
        (Language::Japanese, "docs") => "ドキュメント",
        (Language::English, "save") => "Save",
        (Language::Japanese, "save") => "保存",
        (Language::English, "settings") => "Settings",
        (Language::Japanese, "settings") => "設定",
        (Language::English, "language") => "Language",
        (Language::Japanese, "language") => "言語",
        (Language::English, "theme") => "Theme",
        (Language::Japanese, "theme") => "テーマ",
        (Language::English, "version") => "Version",
        (Language::Japanese, "version") => "バージョン",
        (Language::English, "simd") => "SIMD",
        (Language::Japanese, "simd") => "SIMD",
        (Language::English, "license") => "License",
        (Language::Japanese, "license") => "ライセンス",
        (Language::English, "launch") => "Launch",
        (Language::Japanese, "launch") => "起動",
        (Language::English, "launching") => "Launching…",
        (Language::Japanese, "launching") => "起動中…",
        (Language::English, "back") => "Back",
        (Language::Japanese, "back") => "戻る",
        (Language::English, "theme.light") => "Light",
        (Language::Japanese, "theme.light") => "ライト",
        (Language::English, "theme.dark") => "Dark",
        (Language::Japanese, "theme.dark") => "ダーク",
        (Language::English, "theme.system") => "System",
        (Language::Japanese, "theme.system") => "システム",

        // Tools
        (Language::English, "tool.studio_monitor") => "Studio Monitor",
        (Language::Japanese, "tool.studio_monitor") => "Studio Monitor",
        (Language::English, "tool.studio_monitor.desc") => "Browse and view OMT sources on the LAN",
        (Language::Japanese, "tool.studio_monitor.desc") => {
            "LAN上のOMTソースを一覧表示・プレビュー"
        }
        (Language::English, "tool.test_patterns") => "Test Patterns",
        (Language::Japanese, "tool.test_patterns") => "Test Patterns",
        (Language::English, "tool.test_patterns.desc") => {
            "Pick a pattern and send video + tone over OMT"
        }
        (Language::Japanese, "tool.test_patterns.desc") => {
            "パターンを選んで映像とトーンをOMTで送出"
        }
        (Language::English, "tool.config_manager") => "Config Manager",
        (Language::Japanese, "tool.config_manager") => "Config Manager",
        (Language::English, "tool.config_manager.desc") => {
            "View and edit the global OMT settings.xml"
        }
        (Language::Japanese, "tool.config_manager.desc") => "OMT全体の settings.xml を表示・編集",
        (Language::English, "tool.discovery_server") => "Discovery Server",
        (Language::Japanese, "tool.discovery_server") => "Discovery Server",
        (Language::English, "tool.discovery_server.desc") => {
            "Run an OMT discovery server for networks that block multicast"
        }
        (Language::Japanese, "tool.discovery_server.desc") => {
            "マルチキャストが使えないネットワーク向けのOMT Discovery Server"
        }
        (Language::English, "tool.multiviewer") => "Multiviewer",
        (Language::Japanese, "tool.multiviewer") => "Multiviewer",
        (Language::English, "tool.multiviewer.desc") => {
            "Arrange multiple OMT sources in an editable GPU-resident mosaic"
        }
        (Language::Japanese, "tool.multiviewer.desc") => {
            "複数のOMTソースを編集可能なモザイクでGPUのまま表示"
        }
        (Language::English, "tool.unavailable") => "Not installed",
        (Language::Japanese, "tool.unavailable") => "未インストール",

        // Updater
        (Language::English, "update.check") => "Check for updates",
        (Language::Japanese, "update.check") => "更新を確認",
        (Language::English, "update.checking") => "Checking for updates…",
        (Language::Japanese, "update.checking") => "更新を確認しています…",
        (Language::English, "update.available.title") => "Update available",
        (Language::Japanese, "update.available.title") => "更新があります",
        (Language::English, "update.available.body") => {
            "Version {version} is ready to download. OMT Tools will restart when installation finishes."
        }
        (Language::Japanese, "update.available.body") => {
            "バージョン {version} をダウンロードできます。インストール完了後に OMT Tools が自動で再起動します。"
        }
        (Language::English, "update.install") => "Install and restart",
        (Language::Japanese, "update.install") => "インストールして再起動",
        (Language::English, "update.later") => "Not now",
        (Language::Japanese, "update.later") => "今はしない",
        (Language::English, "update.none") => "You're up to date.",
        (Language::Japanese, "update.none") => "最新バージョンです。",
        (Language::English, "update.installing") => {
            "Downloading and installing… OMT Tools will restart automatically."
        }
        (Language::Japanese, "update.installing") => {
            "更新をダウンロードしてインストールしています… 完了すると自動で再起動します。"
        }
        (Language::English, "update.failed") => "Could not check for updates.",
        (Language::Japanese, "update.failed") => "更新の確認に失敗しました。",

        // Monitor
        (Language::English, "monitor.sources") => "Sources",
        (Language::Japanese, "monitor.sources") => "ソース",
        (Language::English, "monitor.refresh") => "Refresh",
        (Language::Japanese, "monitor.refresh") => "更新",
        (Language::English, "monitor.no_sources") => "No OMT sources discovered",
        (Language::Japanese, "monitor.no_sources") => "OMTソースが見つかりません",
        (Language::English, "monitor.waiting") => "Waiting for video…",
        (Language::Japanese, "monitor.waiting") => "映像待機中…",
        (Language::English, "monitor.stalled") => "SIGNAL LOST",
        (Language::Japanese, "monitor.stalled") => "信号途絶",
        (Language::English, "monitor.alpha_mask") => "Alpha mask",
        (Language::Japanese, "monitor.alpha_mask") => "アルファマスク",
        (Language::English, "monitor.fit") => "Fit",
        (Language::Japanese, "monitor.fit") => "フィット",
        (Language::English, "monitor.fill") => "Fill",
        (Language::Japanese, "monitor.fill") => "フィル",
        (Language::English, "monitor.stats") => "Statistics",
        (Language::Japanese, "monitor.stats") => "統計",
        (Language::English, "monitor.source_info") => "Source",
        (Language::Japanese, "monitor.source_info") => "ソース情報",
        (Language::English, "monitor.log") => "Log",
        (Language::Japanese, "monitor.log") => "ログ",
        (Language::English, "monitor.log_realtime") => "Realtime",
        (Language::Japanese, "monitor.log_realtime") => "リアルタイム",
        (Language::English, "monitor.log_append") => "Append",
        (Language::Japanese, "monitor.log_append") => "追記",
        (Language::English, "monitor.zoom_reset") => "100%",
        (Language::Japanese, "monitor.zoom_reset") => "100%",
        (Language::English, "monitor.clear_log") => "Clear",
        (Language::Japanese, "monitor.clear_log") => "クリア",
        (Language::English, "monitor.none") => "None",
        (Language::Japanese, "monitor.none") => "なし",
        (Language::English, "monitor.fullscreen") => "Fullscreen",
        (Language::Japanese, "monitor.fullscreen") => "全画面表示",
        (Language::English, "monitor.settings") => "Settings",
        (Language::Japanese, "monitor.settings") => "設定",
        (Language::English, "monitor.audio") => "Audio",
        (Language::Japanese, "monitor.audio") => "音声",
        (Language::English, "monitor.video") => "Video",
        (Language::Japanese, "monitor.video") => "映像",
        (Language::English, "monitor.overlay") => "Overlay",
        (Language::Japanese, "monitor.overlay") => "オーバーレイ",
        (Language::English, "monitor.help") => "Help",
        (Language::Japanese, "monitor.help") => "ヘルプ",
        (Language::English, "monitor.exit") => "Exit",
        (Language::Japanese, "monitor.exit") => "終了",
        (Language::English, "monitor.audio_boost") => "Boost",
        (Language::Japanese, "monitor.audio_boost") => "ブースト",
        (Language::English, "monitor.audio_volume") => "Volume",
        (Language::Japanese, "monitor.audio_volume") => "音量",
        (Language::English, "monitor.audio_output") => "Audio output",
        (Language::Japanese, "monitor.audio_output") => "音声出力先",
        (Language::English, "monitor.audio_active") => "Active output",
        (Language::Japanese, "monitor.audio_active") => "使用中の出力",
        (Language::English, "monitor.audio_default") => "System default",
        (Language::Japanese, "monitor.audio_default") => "システム既定",
        (Language::English, "monitor.audio_system_default") => "default",
        (Language::Japanese, "monitor.audio_system_default") => "既定",
        (Language::English, "monitor.audio_none") => "No output devices found",
        (Language::Japanese, "monitor.audio_none") => "出力デバイスが見つかりません",
        (Language::English, "monitor.audio_unavailable") => "No audio output",
        (Language::Japanese, "monitor.audio_unavailable") => "音声出力なし",
        (Language::English, "monitor.audio_unavailable_hint") => {
            "Video continues playing. Choose another output device above."
        }
        (Language::Japanese, "monitor.audio_unavailable_hint") => {
            "映像の再生は続きます。上から別の出力先を選んでください。"
        }
        (Language::English, "monitor.playout_immediate") => "Present on arrival",
        (Language::Japanese, "monitor.playout_immediate") => "受信したまま出す",
        (Language::English, "monitor.playout_immediate_info") => {
            "Skips the delay buffers below and outputs video and audio as they arrive, without timestamp sync."
        }
        (Language::Japanese, "monitor.playout_immediate_info") => {
            "下の遅延バッファを使わず、届いた映像と音声をタイムスタンプ同期なしで出力します。"
        }
        (Language::English, "monitor.av_buffer") => "A/V buffer",
        (Language::Japanese, "monitor.av_buffer") => "A/Vバッファ",
        (Language::English, "monitor.buffer_video") => "Video delay",
        (Language::Japanese, "monitor.buffer_video") => "映像遅延",
        (Language::English, "monitor.buffer_audio") => "Audio delay",
        (Language::Japanese, "monitor.buffer_audio") => "音声遅延",
        (Language::English, "monitor.buffer_link") => "Link video & audio",
        (Language::Japanese, "monitor.buffer_link") => "映像と音声をリンク",
        (Language::English, "monitor.buffer_unlink_info") => {
            "When off, video and audio delays are set separately and may not stay in sync."
        }
        (Language::Japanese, "monitor.buffer_unlink_info") => {
            "オフにすると映像と音声の遅延を別々に設定でき、映像と音声の同期は自動調整されなくなります。"
        }
        (Language::English, "monitor.buffer_ms") => "Milliseconds",
        (Language::Japanese, "monitor.buffer_ms") => "ミリ秒",
        (Language::English, "monitor.buffer_frame") => "frame",
        (Language::Japanese, "monitor.buffer_frame") => "フレーム",
        (Language::English, "monitor.buffer_frames") => "frames",
        (Language::Japanese, "monitor.buffer_frames") => "フレーム",
        (Language::English, "monitor.buffer_equiv") => "≈",
        (Language::Japanese, "monitor.buffer_equiv") => "≈",
        (Language::English, "monitor.quality") => "Quality",
        (Language::Japanese, "monitor.quality") => "品質",
        (Language::English, "monitor.quality_default") => "Default",
        (Language::Japanese, "monitor.quality_default") => "既定",
        (Language::English, "monitor.quality_low") => "Low",
        (Language::Japanese, "monitor.quality_low") => "低",
        (Language::English, "monitor.quality_medium") => "Medium",
        (Language::Japanese, "monitor.quality_medium") => "中",
        (Language::English, "monitor.quality_high") => "High",
        (Language::Japanese, "monitor.quality_high") => "高",
        (Language::English, "monitor.quality_low_bw") => "Low Bandwidth",
        (Language::Japanese, "monitor.quality_low_bw") => "低帯域",
        (Language::English, "monitor.decode") => "Decode",
        (Language::Japanese, "monitor.decode") => "デコード",
        (Language::English, "monitor.decode_cpu") => "CPU",
        (Language::Japanese, "monitor.decode_cpu") => "CPU",
        (Language::English, "monitor.decode_gpu") => "WGPU",
        (Language::Japanese, "monitor.decode_gpu") => "WGPU",
        (Language::English, "monitor.decode_gpu_unavailable") => {
            "WGPU decode is unavailable on this system. Using CPU decode instead."
        }
        (Language::Japanese, "monitor.decode_gpu_unavailable") => {
            "この環境では WGPU デコードを利用できません。代わりに CPU デコードを使用します。"
        }
        (Language::English, "monitor.safe_area") => "Safe areas",
        (Language::Japanese, "monitor.safe_area") => "セーフエリア",
        (Language::English, "monitor.vu_meter") => "VU meter",
        (Language::Japanese, "monitor.vu_meter") => "VUメーター",
        (Language::English, "monitor.preferences") => "Preferences",
        (Language::Japanese, "monitor.preferences") => "環境設定",
        (Language::English, "monitor.license_spdx") => "PolyForm Shield License 1.0.0",
        (Language::Japanese, "monitor.license_spdx") => "PolyForm Shield ライセンス 1.0.0",
        (Language::English, "monitor.license_body") => {
            "Copyright (c) MikanseiLaboratory. You may use, modify, and distribute this software under the PolyForm Shield 1.0.0 terms, except to provide a competing product."
        }
        (Language::Japanese, "monitor.license_body") => {
            "Copyright (c) MikanseiLaboratory. PolyForm Shield 1.0.0 の条件下で、本ソフトウェアの使用・改変・再配布が許可されています。競合製品の提供には使えません。"
        }
        (Language::English, "monitor.license_link") => "View full license on GitHub",
        (Language::Japanese, "monitor.license_link") => "GitHubで全文を表示",
        (Language::English, "monitor.host") => "Host",
        (Language::Japanese, "monitor.host") => "ホスト",
        (Language::English, "monitor.disconnect") => "Disconnect",
        (Language::Japanese, "monitor.disconnect") => "切断",

        // Monitor clean feed output
        (Language::English, "monitor.output") => "Clean feed",
        (Language::Japanese, "monitor.output") => "クリーンフィード",
        (Language::English, "monitor.output_section") => "Clean feed output",
        (Language::Japanese, "monitor.output_section") => "クリーンフィード出力",
        (Language::English, "monitor.output_description") => {
            "Send a clean feed — the picture without the operator UI — borderless fullscreen to another display."
        }
        (Language::Japanese, "monitor.output_description") => {
            "操作UIのないクリーンな映像を、別のディスプレイへ枠なし全画面で出力します。"
        }
        (Language::English, "monitor.output_display") => "Clean feed display",
        (Language::Japanese, "monitor.output_display") => "クリーンフィードの出力先",
        (Language::English, "monitor.output_send") => "Send clean feed",
        (Language::Japanese, "monitor.output_send") => "クリーンフィードを出力",
        (Language::English, "monitor.output_stop") => "Stop clean feed",
        (Language::Japanese, "monitor.output_stop") => "クリーンフィードを停止",
        (Language::English, "monitor.output_running") => "Clean feed running",
        (Language::Japanese, "monitor.output_running") => "クリーンフィード出力中",
        (Language::English, "monitor.output_auto") => "Automatic (other display)",
        (Language::Japanese, "monitor.output_auto") => "自動（別のディスプレイ）",
        (Language::English, "monitor.output_primary") => "Primary",
        (Language::Japanese, "monitor.output_primary") => "メイン",
        (Language::English, "monitor.output_here") => "This window",
        (Language::Japanese, "monitor.output_here") => "このウィンドウ",
        (Language::English, "monitor.output_refresh_displays") => "Refresh displays",
        (Language::Japanese, "monitor.output_refresh_displays") => "ディスプレイを再検出",
        (Language::English, "monitor.output_no_second_display") => {
            "Connect a second display in extended mode to use the clean feed."
        }
        (Language::Japanese, "monitor.output_no_second_display") => {
            "クリーンフィードを使うには、セカンドディスプレイを拡張表示で接続してください。"
        }
        (Language::English, "monitor.output_same_display") => {
            "Clean feed cannot use the display running Studio Monitor. Move this window or choose another display."
        }
        (Language::Japanese, "monitor.output_same_display") => {
            "Studio Monitor を表示しているディスプレイには出力できません。このウィンドウを移動するか、別のディスプレイを選んでください。"
        }
        (Language::English, "monitor.output_missing_display") => {
            "Clean feed stopped because its display was disconnected. Reconnect it or choose another display."
        }
        (Language::Japanese, "monitor.output_missing_display") => {
            "出力先のディスプレイが切断されたため、クリーンフィードを停止しました。再接続するか、別のディスプレイを選んでください。"
        }
        (Language::English, "monitor.output_operator_unknown") => {
            "This platform does not report which display runs Studio Monitor. Choose a clean feed display manually."
        }
        (Language::Japanese, "monitor.output_operator_unknown") => {
            "この環境では Studio Monitor を表示しているディスプレイを判別できません。クリーンフィードの出力先を手動で選んでください。"
        }
        (Language::English, "monitor.output_hint") => {
            "The operator window stays here. The clean feed opens borderless fullscreen on the selected display."
        }
        (Language::Japanese, "monitor.output_hint") => {
            "操作画面はこのディスプレイのまま、選択したディスプレイにクリーンフィードを枠なし全画面で表示します。"
        }
        (Language::English, "monitor.output_clean_hint") => {
            "All overlays are off by default so the clean feed stays picture-only."
        }
        (Language::Japanese, "monitor.output_clean_hint") => {
            "既定ではすべてのオーバーレイがオフで、映像のみを出力します。"
        }
        (Language::English, "monitor.output_overlays") => "Clean feed overlays",
        (Language::Japanese, "monitor.output_overlays") => "クリーンフィードのオーバーレイ",
        (Language::English, "monitor.output_window") => "Clean feed window",
        (Language::Japanese, "monitor.output_window") => "クリーンフィードのウィンドウ",
        (Language::English, "monitor.output_show_cursor") => "Show cursor",
        (Language::Japanese, "monitor.output_show_cursor") => "カーソルを表示",
        (Language::English, "monitor.output_always_on_top") => "Always on top",
        (Language::Japanese, "monitor.output_always_on_top") => "常に最前面",
        (Language::English, "monitor.output_window_hint") => {
            "Click the clean feed or press Esc or F9 to stop output."
        }
        (Language::Japanese, "monitor.output_window_hint") => {
            "クリーンフィードをクリックするか、Esc または F9 を押すと出力を停止できます。"
        }
        (Language::English, "monitor.output_tally") => "Tally border",
        (Language::Japanese, "monitor.output_tally") => "タリー枠",
        (Language::English, "monitor.output_warnings") => "Warnings",
        (Language::Japanese, "monitor.output_warnings") => "警告表示",
        (Language::English, "monitor.output_window_title") => "OMT Studio Monitor — Clean Feed",
        (Language::Japanese, "monitor.output_window_title") => {
            "OMT Studio Monitor — クリーンフィード"
        }
        (Language::English, "monitor.output_connecting") => "CONNECTING…",
        (Language::Japanese, "monitor.output_connecting") => "接続中…",
        (Language::English, "monitor.output_reconnecting") => "RECONNECTING",
        (Language::Japanese, "monitor.output_reconnecting") => "再接続中",
        (Language::English, "monitor.output_no_signal") => "NO SIGNAL",
        (Language::Japanese, "monitor.output_no_signal") => "信号なし",
        (Language::English, "monitor.output_pgm") => "PGM",
        (Language::Japanese, "monitor.output_pgm") => "PGM",
        (Language::English, "monitor.output_tooltip") => {
            "Send the clean feed borderless fullscreen to another display (F9)."
        }
        (Language::Japanese, "monitor.output_tooltip") => {
            "クリーンフィードを別のディスプレイへ枠なし全画面で出力します（F9）"
        }
        (Language::English, "monitor.output_stop_tooltip") => "Stop the clean feed (F9).",
        (Language::Japanese, "monitor.output_stop_tooltip") => "クリーンフィードを停止します（F9）",
        (Language::English, "monitor.output_alpha_note") => {
            "Alpha mask preview also changes the clean feed picture, so it is turned off when the clean feed starts."
        }
        (Language::Japanese, "monitor.output_alpha_note") => {
            "アルファマスク表示はクリーンフィードの映像にも反映されます。出力開始時にオフになります。"
        }

        // Patterns
        (Language::English, "patterns.start") => "Start sending",
        (Language::Japanese, "patterns.start") => "送出を開始",
        (Language::English, "patterns.stop") => "Stop sending",
        (Language::Japanese, "patterns.stop") => "送出を停止",
        (Language::English, "patterns.name") => "Source name",
        (Language::Japanese, "patterns.name") => "ソース名",
        (Language::English, "patterns.restart_required") => {
            "Stop sending to change the source name, resolution, or framerate."
        }
        (Language::Japanese, "patterns.restart_required") => {
            "ソース名・解像度・フレームレートを変更するには送出を停止してください。"
        }
        (Language::English, "patterns.name_in_use") => {
            "Could not start sending: another source on this machine already uses this name. Stop it or enter a different name."
        }
        (Language::Japanese, "patterns.name_in_use") => {
            "送出を開始できませんでした。このマシンで同名のソースがすでに動作しています。別のソースを停止するか、ソース名を変更してください。"
        }
        (Language::English, "patterns.pattern") => "Pattern",
        (Language::Japanese, "patterns.pattern") => "パターン",
        (Language::English, "patterns.animate") => "Animate",
        (Language::Japanese, "patterns.animate") => "アニメーション",
        (Language::English, "patterns.anim_speed_h") => "H speed",
        (Language::Japanese, "patterns.anim_speed_h") => "横スピード",
        (Language::English, "patterns.anim_speed_v") => "V speed",
        (Language::Japanese, "patterns.anim_speed_v") => "縦スピード",
        (Language::English, "patterns.frame_buffer") => "Frame buffer",
        (Language::Japanese, "patterns.frame_buffer") => "フレームバッファ",
        (Language::English, "patterns.tone") => "Tone",
        (Language::Japanese, "patterns.tone") => "トーン",
        (Language::English, "patterns.tone_mute") => "Mute (−∞)",
        (Language::Japanese, "patterns.tone_mute") => "ミュート (−∞)",
        (Language::English, "patterns.tone_hz") => "Frequency",
        (Language::Japanese, "patterns.tone_hz") => "周波数",
        (Language::English, "patterns.tone_level") => "Level",
        (Language::Japanese, "patterns.tone_level") => "レベル",
        (Language::English, "patterns.sample_rate") => "Sample rate",
        (Language::Japanese, "patterns.sample_rate") => "サンプルレート",
        (Language::English, "patterns.channels") => "Channels",
        (Language::Japanese, "patterns.channels") => "チャンネル",
        (Language::English, "patterns.samples") => "Samples / packet",
        (Language::Japanese, "patterns.samples") => "サンプル／パケット",
        (Language::English, "patterns.resolution") => "Resolution",
        (Language::Japanese, "patterns.resolution") => "解像度",
        (Language::English, "patterns.fps") => "Framerate",
        (Language::Japanese, "patterns.fps") => "フレームレート",
        (Language::English, "patterns.profile") => "Quality",
        (Language::Japanese, "patterns.profile") => "品質",
        (Language::English, "patterns.settings") => "Settings",
        (Language::Japanese, "patterns.settings") => "設定",
        (Language::English, "patterns.image") => "Custom images",
        (Language::Japanese, "patterns.image") => "カスタム画像",
        (Language::English, "patterns.image_add") => "Add image…",
        (Language::Japanese, "patterns.image_add") => "画像を追加…",
        (Language::English, "patterns.image_remove") => "Remove from list",
        (Language::Japanese, "patterns.image_remove") => "一覧から外す",
        (Language::English, "patterns.image_reveal") => {
            #[cfg(target_os = "windows")]
            {
                "Reveal in Explorer"
            }
            #[cfg(target_os = "macos")]
            {
                "Reveal in Finder"
            }
            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            {
                "Show in Folder"
            }
        }
        (Language::Japanese, "patterns.image_reveal") => {
            #[cfg(target_os = "windows")]
            {
                "エクスプローラーで表示"
            }
            #[cfg(target_os = "macos")]
            {
                "Finder で表示"
            }
            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            {
                "フォルダーで表示"
            }
        }
        (Language::English, "patterns.sending") => "Sending",
        (Language::Japanese, "patterns.sending") => "送出中",
        (Language::English, "patterns.idle") => "Stopped",
        (Language::Japanese, "patterns.idle") => "停止中",
        (Language::English, "patterns.output") => "Output preview",
        (Language::Japanese, "patterns.output") => "出力プレビュー",
        (Language::English, "patterns.stats") => "Statistics",
        (Language::Japanese, "patterns.stats") => "統計",
        (Language::English, "patterns.clients") => "Clients",
        (Language::Japanese, "patterns.clients") => "クライアント",
        (Language::English, "patterns.connections") => "Connections",
        (Language::Japanese, "patterns.connections") => "接続数",
        (Language::English, "patterns.video_subs") => "Video subs",
        (Language::Japanese, "patterns.video_subs") => "映像接続数",
        (Language::English, "patterns.audio_subs") => "Audio subs",
        (Language::Japanese, "patterns.audio_subs") => "音声接続数",
        (Language::English, "patterns.perf_warn") => {
            "Encode cannot sustain target FPS — lower quality"
        }
        (Language::Japanese, "patterns.perf_warn") => {
            "目標FPSを維持できません — 品質を下げてください"
        }

        // Config Manager
        (Language::English, "config.path") => "File",
        (Language::Japanese, "config.path") => "ファイル",
        (Language::English, "config.reload") => "Reload",
        (Language::Japanese, "config.reload") => "再読込",
        (Language::English, "config.reveal") => "Show in folder",
        (Language::Japanese, "config.reveal") => "フォルダーで表示",
        (Language::English, "config.discovery") => "Discovery Server",
        (Language::Japanese, "config.discovery") => "Discovery Server",
        (Language::English, "config.discovery_hint") => {
            "Example: omt://192.168.0.10:6399 — empty means DNS-SD (LAN multicast)"
        }
        (Language::Japanese, "config.discovery_hint") => {
            "例: omt://192.168.0.10:6399 — 空欄は DNS-SD（LAN のマルチキャスト検索）"
        }
        (Language::English, "config.clear_discovery") => "Clear field (use DNS-SD)",
        (Language::Japanese, "config.clear_discovery") => "空欄にする（DNS-SD）",
        (Language::English, "config.dns_sd_cleared") => {
            "Discovery Server cleared. Click Save to apply DNS-SD."
        }
        (Language::Japanese, "config.dns_sd_cleared") => {
            "Discovery Server を空欄にしました。「保存」を押すと DNS-SD が適用されます。"
        }
        (Language::English, "config.dns_sd_already") => {
            "Discovery Server is already empty (DNS-SD). Click Save if settings.xml still has a server URL."
        }
        (Language::Japanese, "config.dns_sd_already") => {
            "Discovery Server はすでに空欄です（DNS-SD）。settings.xml に URL が残っている場合は「保存」を押してください。"
        }
        (Language::English, "config.mode_dns_sd") => "Mode: DNS-SD",
        (Language::Japanese, "config.mode_dns_sd") => "モード: DNS-SD",
        (Language::English, "config.mode_unicast") => "Mode: unicast Discovery Server",
        (Language::Japanese, "config.mode_unicast") => "モード: 指定サーバー",
        (Language::English, "config.ph_discovery") => "omt://192.168.0.10:6399",
        (Language::Japanese, "config.ph_discovery") => "omt://192.168.0.10:6399",
        (Language::English, "config.port_range") => "Port range",
        (Language::Japanese, "config.port_range") => "使用ポート範囲",
        (Language::English, "config.port_range_sep") => "~",
        (Language::Japanese, "config.port_range_sep") => "～",
        (Language::English, "config.port_range_hint") => {
            "TCP ports senders may bind (default 6400 ~ 6600)"
        }
        (Language::Japanese, "config.port_range_hint") => {
            "送信側が使う TCP ポート範囲（既定 6400 ～ 6600）"
        }
        (Language::English, "config.port_start") => "Start",
        (Language::Japanese, "config.port_start") => "開始",
        (Language::English, "config.port_end") => "End",
        (Language::Japanese, "config.port_end") => "終了",
        (Language::English, "config.ph_port_start") => "6400",
        (Language::Japanese, "config.ph_port_start") => "6400",
        (Language::English, "config.ph_port_end") => "6600",
        (Language::Japanese, "config.ph_port_end") => "6600",
        (Language::English, "config.extra") => "Extra keys",
        (Language::Japanese, "config.extra") => "追加キー",
        (Language::English, "config.extra_hint") => {
            "Extra XML tags. Key is the element name, value is the text inside."
        }
        (Language::Japanese, "config.extra_hint") => {
            "追加の XML タグです。キーが要素名、値が中身です。"
        }
        (Language::English, "config.add") => "Add",
        (Language::Japanese, "config.add") => "追加",
        (Language::English, "config.delete") => "Remove",
        (Language::Japanese, "config.delete") => "削除",
        (Language::English, "config.key") => "Key",
        (Language::Japanese, "config.key") => "キー",
        (Language::English, "config.value") => "Value",
        (Language::Japanese, "config.value") => "値",
        (Language::English, "config.ph_key") => "VendorKey",
        (Language::Japanese, "config.ph_key") => "VendorKey",
        (Language::English, "config.ph_value") => "example",
        (Language::Japanese, "config.ph_value") => "example",
        (Language::English, "config.xml_preview") => "settings.xml (preview)",
        (Language::Japanese, "config.xml_preview") => "settings.xml（プレビュー）",
        (Language::English, "config.xml_preview_hint") => {
            "Read-only live view of what Save will write"
        }
        (Language::Japanese, "config.xml_preview_hint") => {
            "保存すると書き込まれる内容のリアルタイム表示（読み取り専用）"
        }
        (Language::English, "config.saved") => "Saved to settings.xml.",
        (Language::Japanese, "config.saved") => "settings.xml に保存しました。",
        (Language::English, "config.reloaded") => "Reloaded from settings.xml.",
        (Language::Japanese, "config.reloaded") => "settings.xml から再読込しました。",

        // Discovery Server GUI
        (Language::English, "discovery.bind") => "Bind address",
        (Language::Japanese, "discovery.bind") => "バインドアドレス",
        (Language::English, "discovery.port") => "Port",
        (Language::Japanese, "discovery.port") => "ポート",
        (Language::English, "discovery.start") => "Start server",
        (Language::Japanese, "discovery.start") => "サーバーを開始",
        (Language::English, "discovery.stop") => "Stop server",
        (Language::Japanese, "discovery.stop") => "サーバーを停止",
        (Language::English, "discovery.running") => "Running",
        (Language::Japanese, "discovery.running") => "稼働中",
        (Language::English, "discovery.stopped") => "Stopped",
        (Language::Japanese, "discovery.stopped") => "停止中",
        (Language::English, "discovery.peers") => "Clients",
        (Language::Japanese, "discovery.peers") => "クライアント",
        (Language::English, "discovery.sources") => "Registered sources",
        (Language::Japanese, "discovery.sources") => "登録ソース",
        (Language::English, "discovery.none") => "No sources registered",
        (Language::Japanese, "discovery.none") => "登録されたソースはありません",
        (Language::English, "discovery.log") => "Event log",
        (Language::Japanese, "discovery.log") => "イベントログ",
        (Language::English, "discovery.clear_log") => "Clear",
        (Language::Japanese, "discovery.clear_log") => "クリア",
        (Language::English, "discovery.bind_hint") => {
            "Select an interface below or enter an IP address. Stop the server to change bind settings."
        }
        (Language::Japanese, "discovery.bind_hint") => {
            "下のインターフェイスを選ぶか、IPアドレスを入力してください。変更するにはサーバーを停止します。"
        }
        (Language::English, "discovery.nic") => "Network interface",
        (Language::Japanese, "discovery.nic") => "ネットワークインターフェイス",
        (Language::English, "discovery.nic_all") => "All (::)",
        (Language::Japanese, "discovery.nic_all") => "すべて (::)",
        (Language::English, "discovery.nic_all_v4") => "All IPv4 (0.0.0.0)",
        (Language::Japanese, "discovery.nic_all_v4") => "すべて IPv4 (0.0.0.0)",

        _ => "???",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_language() {
        assert_eq!("ja".parse::<Language>().unwrap(), Language::Japanese);
        assert_eq!("en".parse::<Language>().unwrap(), Language::English);
    }

    #[test]
    fn required_keys_present() {
        let keys = [
            "app.title",
            "settings",
            "docs",
            "save",
            "language",
            "theme",
            "version",
            "simd",
            "update.check",
            "update.available.body",
            "tool.studio_monitor",
            "tool.test_patterns",
            "tool.config_manager",
            "tool.discovery_server",
            "tool.multiviewer",
            "monitor.stalled",
            "monitor.output",
            "monitor.output_section",
            "monitor.output_display",
            "monitor.output_no_second_display",
            "monitor.output_same_display",
            "monitor.output_tally",
            "monitor.output_warnings",
            "monitor.output_window",
            "monitor.output_show_cursor",
            "monitor.output_always_on_top",
            "monitor.output_window_title",
            "patterns.start",
            "patterns.restart_required",
            "patterns.name_in_use",
            "config.path",
            "config.port_range",
            "config.xml_preview",
            "config.ph_discovery",
            "discovery.start",
            "discovery.nic",
        ];
        for key in keys {
            assert_ne!(t(Language::English, key), key, "missing en key {key}");
            assert_ne!(t(Language::Japanese, key), key, "missing ja key {key}");
        }
    }
}
