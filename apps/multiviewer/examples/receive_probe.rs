//! Diagnostic CPU receiver used while validating local OMT senders.

use std::time::Duration;

use openmediatransport::{FrameType, ReceiverConfig, ReceiverSession};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "omt://127.0.0.1:6400/Multiviewer Test Pattern".into());
    let session = ReceiverSession::connect(
        url,
        ReceiverConfig {
            frame_types: FrameType::VIDEO,
            auto_reconnect: false,
            connect_timeout: Duration::from_secs(3),
            ..ReceiverConfig::default()
        },
    )?;
    println!("state {:?}", session.state());
    for i in 0..10 {
        match session.recv_video_timeout(Duration::from_millis(500)) {
            Some(frame) => println!(
                "{i}: {}x{} {} bytes state {:?}",
                frame.width,
                frame.height,
                frame.pixels.len(),
                session.state()
            ),
            None => println!(
                "{i}: none state {:?} err {:?}",
                session.state(),
                session.last_error()
            ),
        }
    }
    Ok(())
}
