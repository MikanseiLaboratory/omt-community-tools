//! GPU-resident OMT receive path for multiview and other compositors.
//!
//! Unlike [`crate::ReceiveWorker`], this worker never reads a decoded picture
//! back to the CPU and does not hand it to the audio playout engine. The
//! decoded `wgpu` texture is published in a latest-wins slot on the caller's
//! device, so a renderer using the same device can sample it directly.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use openmediatransport::{
    DecodedVideoGpuFrame, FrameType, GpuDecodeMode, GpuVideoContext, Quality, ReceiverConfig,
    ReceiverSession, SessionState,
};
use parking_lot::Mutex;

use crate::audio_out::AudioLevels;

/// Options for opening a GPU-resident OMT receive session.
#[derive(Debug, Clone)]
pub struct GpuReceiveOptions {
    /// Connectable `omt://` URL.
    pub url: String,
    /// Discovery-time address candidates, in preference order.
    pub addresses: Vec<String>,
    /// Suggested source encode quality.
    pub quality: Quality,
    /// Request the source's reduced-bandwidth Preview stream.
    pub preview: bool,
}

impl GpuReceiveOptions {
    /// Create options with the multiviewer defaults.
    pub fn multiview(url: impl Into<String>, addresses: Vec<String>) -> Self {
        Self {
            url: url.into(),
            addresses,
            quality: Quality::Low,
            preview: true,
        }
    }
}

/// Counters for the GPU receive path. No counter in this struct implies a
/// CPU pixel copy; the worker only takes ownership of decoded textures.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GpuReceiveCounters {
    /// Decoded textures published into the latest slot.
    pub frames_received: u64,
    /// Decoded textures displaced from the latest slot before the UI took them.
    pub frames_replaced: u64,
    /// Audio packets consumed for peak metering.
    pub audio_packets: u64,
}

/// State shared between the receive thread and the UI.
pub struct GpuReceiveShared {
    latest: Mutex<Option<DecodedVideoGpuFrame>>,
    state: Mutex<SessionState>,
    error: Mutex<Option<String>>,
    audio_levels: Mutex<AudioLevels>,
    frames_received: AtomicU64,
    frames_replaced: AtomicU64,
    audio_packets: AtomicU64,
}

impl Default for GpuReceiveShared {
    fn default() -> Self {
        Self {
            latest: Mutex::new(None),
            state: Mutex::new(SessionState::Stopped),
            error: Mutex::new(None),
            audio_levels: Mutex::new(AudioLevels::default()),
            frames_received: AtomicU64::new(0),
            frames_replaced: AtomicU64::new(0),
            audio_packets: AtomicU64::new(0),
        }
    }
}

impl std::fmt::Debug for GpuReceiveShared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GpuReceiveShared").finish_non_exhaustive()
    }
}

impl GpuReceiveShared {
    /// Take the newest decoded GPU texture, if one has arrived.
    pub fn take_latest(&self) -> Option<DecodedVideoGpuFrame> {
        self.latest.lock().take()
    }

    /// Latest transport state reported by OMT.
    pub fn state(&self) -> SessionState {
        *self.state.lock()
    }

    /// Last connection or transport error.
    pub fn error(&self) -> Option<String> {
        self.error.lock().clone()
    }

    /// Latest audio peaks, computed from decoded PCM without opening a device.
    pub fn audio_levels(&self) -> AudioLevels {
        *self.audio_levels.lock()
    }

    /// Snapshot of receive counters.
    pub fn counters(&self) -> GpuReceiveCounters {
        GpuReceiveCounters {
            frames_received: self.frames_received.load(Ordering::Relaxed),
            frames_replaced: self.frames_replaced.load(Ordering::Relaxed),
            audio_packets: self.audio_packets.load(Ordering::Relaxed),
        }
    }
}

enum Command {
    Connect(GpuReceiveOptions),
    Disconnect,
    Shutdown,
}

/// Background worker owning one OMT receive session on the caller's GPU.
pub struct GpuReceiveWorker {
    tx: Sender<Command>,
    shared: Arc<GpuReceiveShared>,
    join: Option<thread::JoinHandle<()>>,
}

impl GpuReceiveWorker {
    /// Spawn a worker using the device and queue already owned by the renderer.
    pub fn spawn(gpu: GpuVideoContext) -> Self {
        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(GpuReceiveShared::default());
        let thread_shared = Arc::clone(&shared);
        let join = thread::Builder::new()
            .name("omt-gpu-rx".into())
            .spawn(move || worker_loop(rx, gpu, thread_shared))
            .expect("spawn omt-gpu-rx");
        Self {
            tx,
            shared,
            join: Some(join),
        }
    }

    /// Shared state and latest-frame slot.
    pub fn shared(&self) -> Arc<GpuReceiveShared> {
        Arc::clone(&self.shared)
    }

    /// Connect, replacing any current session.
    pub fn connect(&self, options: GpuReceiveOptions) {
        let _ = self.tx.send(Command::Connect(options));
    }

    /// Disconnect and clear the latest texture.
    pub fn disconnect(&self) {
        let _ = self.tx.send(Command::Disconnect);
    }

    /// Ask the thread to stop.
    pub fn shutdown(&self) {
        let _ = self.tx.send(Command::Shutdown);
    }
}

impl Drop for GpuReceiveWorker {
    fn drop(&mut self) {
        let _ = self.tx.send(Command::Shutdown);
        if let Some(join) = self.join.take()
            && join.is_finished()
        {
            let _ = join.join();
        }
    }
}

fn worker_loop(rx: mpsc::Receiver<Command>, gpu: GpuVideoContext, shared: Arc<GpuReceiveShared>) {
    let mut session: Option<ReceiverSession> = None;

    loop {
        let mut pending_connect: Option<GpuReceiveOptions> = None;
        let mut pending_disconnect = false;
        let mut shutdown = false;

        if session.is_none() {
            match rx.recv_timeout(Duration::from_millis(80)) {
                Ok(command) => apply_command(
                    command,
                    &mut pending_connect,
                    &mut pending_disconnect,
                    &mut shutdown,
                ),
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        while let Ok(command) = rx.try_recv() {
            apply_command(
                command,
                &mut pending_connect,
                &mut pending_disconnect,
                &mut shutdown,
            );
            if shutdown {
                break;
            }
        }

        if shutdown {
            if let Some(old) = session.take() {
                old.disconnect();
            }
            return;
        }
        if pending_disconnect {
            if let Some(old) = session.take() {
                old.disconnect();
            }
            clear(&shared);
            *shared.state.lock() = SessionState::Stopped;
            *shared.error.lock() = None;
        }
        if let Some(options) = pending_connect {
            if let Some(old) = session.take() {
                old.disconnect();
            }
            clear(&shared);
            *shared.state.lock() = SessionState::Connecting;
            *shared.error.lock() = None;
            let url = options.url.clone();
            let config = ReceiverConfig {
                frame_types: FrameType::VIDEO | FrameType::AUDIO | FrameType::METADATA,
                quality: options.quality,
                preview: options.preview,
                connect_timeout: Duration::from_secs(5),
                auto_reconnect: true,
                gpu: Some(gpu.clone()),
                gpu_decode_mode: GpuDecodeMode::Fast,
                ..ReceiverConfig::default()
            };
            match ReceiverSession::connect_with_addresses(url, &options.addresses, config) {
                Ok(opened) => {
                    *shared.state.lock() = opened.state();
                    session = Some(opened);
                }
                Err(error) => {
                    *shared.state.lock() = SessionState::Stopped;
                    *shared.error.lock() = Some(error.to_string());
                }
            }
        }

        let Some(receiver) = session.as_ref() else {
            continue;
        };

        drain_audio(receiver, &shared);

        if let Some(frame) = receiver.recv_video_gpu_timeout(Duration::from_millis(6)) {
            publish(frame, &shared);
        }
        while let Some(frame) = receiver.try_recv_video_gpu() {
            publish(frame, &shared);
        }

        drain_audio(receiver, &shared);
        let state = receiver.state();
        *shared.state.lock() = state;
        if state != SessionState::Connected
            && let Some(error) = receiver.last_error()
        {
            *shared.error.lock() = Some(error);
        }
        if state == SessionState::Connected {
            *shared.error.lock() = None;
        }
    }
}

fn apply_command(
    command: Command,
    pending_connect: &mut Option<GpuReceiveOptions>,
    pending_disconnect: &mut bool,
    shutdown: &mut bool,
) {
    match command {
        Command::Connect(options) => {
            *pending_connect = Some(options);
            *pending_disconnect = false;
        }
        Command::Disconnect => {
            *pending_connect = None;
            *pending_disconnect = true;
        }
        Command::Shutdown => *shutdown = true,
    }
}

fn clear(shared: &GpuReceiveShared) {
    *shared.latest.lock() = None;
    *shared.audio_levels.lock() = AudioLevels::default();
}

fn publish(frame: DecodedVideoGpuFrame, shared: &GpuReceiveShared) {
    if let Some(old) = shared.latest.lock().replace(frame) {
        drop(old);
        shared.frames_replaced.fetch_add(1, Ordering::Relaxed);
    }
    shared.frames_received.fetch_add(1, Ordering::Relaxed);
}

fn drain_audio(receiver: &ReceiverSession, shared: &GpuReceiveShared) {
    while let Some(packet) = receiver.try_recv_audio() {
        let levels = peaks(&packet);
        *shared.audio_levels.lock() = levels;
        shared.audio_packets.fetch_add(1, Ordering::Relaxed);
    }
}

fn peaks(packet: &openmediatransport::DecodedAudioFrame) -> AudioLevels {
    let channels = packet.channels.max(1) as usize;
    let samples = packet.samples_per_channel.max(0) as usize;
    let mut peak_l = 0.0_f32;
    let mut peak_r = 0.0_f32;
    for (channel, slot) in [&mut peak_l, &mut peak_r].into_iter().enumerate() {
        let source_channel = channel.min(channels - 1);
        let start = source_channel.saturating_mul(samples).saturating_mul(4);
        let end = start
            .saturating_add(samples.saturating_mul(4))
            .min(packet.pcm_planar_f32.len());
        if start < end {
            let peak =
                packet.pcm_planar_f32[start..end]
                    .chunks_exact(4)
                    .fold(0.0_f32, |acc, bytes| {
                        let sample = f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                        acc.max(sample.abs())
                    });
            *slot = peak;
        }
    }
    AudioLevels {
        peak_l,
        peak_r: if channels > 1 { peak_r } else { 0.0 },
        frames: 0,
        sample_rate: packet.sample_rate,
        channels: packet.channels,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openmediatransport::DecodedAudioFrame;
    use proptest::prelude::*;

    fn audio(channels: i32, samples: i32, data: Vec<f32>) -> DecodedAudioFrame {
        let mut bytes = Vec::new();
        for sample in data {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        DecodedAudioFrame {
            timestamp: 0,
            sample_rate: 48_000,
            channels,
            samples_per_channel: samples,
            active_channels: 0,
            pcm_planar_f32: Arc::from(bytes),
            frame_metadata: None,
        }
    }

    #[test]
    fn peaks_read_planar_little_endian_f32() {
        let packet = audio(2, 2, vec![0.25, -0.5, 0.75, 0.1]);
        let levels = peaks(&packet);
        assert!((levels.peak_l - 0.5).abs() < 0.001);
        assert!((levels.peak_r - 0.75).abs() < 0.001);
        assert_eq!(levels.channels, 2);
        assert_eq!(levels.sample_rate, 48_000);
    }

    #[test]
    fn mono_peak_has_no_right_channel() {
        let packet = audio(1, 3, vec![0.0, 0.1, -0.2]);
        let levels = peaks(&packet);
        assert!((levels.peak_l - 0.2).abs() < 0.001);
        assert_eq!(levels.peak_r, 0.0);
    }

    #[test]
    fn silence_is_zero_not_missing() {
        let packet = audio(2, 2, vec![0.0; 4]);
        let levels = peaks(&packet);
        assert_eq!(levels.peak_l, 0.0);
        assert_eq!(levels.peak_r, 0.0);
        assert_eq!(levels.channels, 2);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(256))]

        #[test]
        fn arbitrary_pcm_never_panics_or_produces_nan_peaks(
            bytes in prop::collection::vec(any::<u8>(), 0..512),
            channels in -4_i32..12,
            samples in -4_i32..128,
        ) {
            let packet = DecodedAudioFrame {
                timestamp: 0,
                sample_rate: 48_000,
                channels,
                samples_per_channel: samples,
                active_channels: 0,
                pcm_planar_f32: Arc::from(bytes),
                frame_metadata: None,
            };
            let levels = peaks(&packet);
            prop_assert!(!levels.peak_l.is_nan());
            prop_assert!(!levels.peak_r.is_nan());
            prop_assert_eq!(levels.channels, channels);
            prop_assert_eq!(levels.sample_rate, 48_000);
            if channels <= 1 {
                prop_assert_eq!(levels.peak_r, 0.0);
            }
        }

        #[test]
        fn finite_planar_samples_match_the_reference_peaks(
            channels in 1_usize..=6,
            samples in 0_usize..=32,
            data in prop::collection::vec(-1.0_f32..1.0, 0..=6 * 32),
        ) {
            let needed = channels * samples;
            let mut planar = data;
            planar.resize(needed, 0.0);
            let packet = audio(channels as i32, samples as i32, planar.clone());
            let levels = peaks(&packet);
            let expected_l = planar[..samples]
                .iter()
                .fold(0.0_f32, |acc, sample| acc.max(sample.abs()));
            let expected_r = if channels > 1 {
                planar[samples..samples * 2]
                    .iter()
                    .fold(0.0_f32, |acc, sample| acc.max(sample.abs()))
            } else {
                0.0
            };
            prop_assert!((levels.peak_l - expected_l).abs() < 0.000_001);
            prop_assert!((levels.peak_r - expected_r).abs() < 0.000_001);
            prop_assert_eq!(levels.channels, channels as i32);
        }
    }
}
