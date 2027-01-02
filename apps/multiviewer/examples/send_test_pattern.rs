//! Small OMT sender for manually checking Multiviewer without building Test Patterns.

use std::thread;
use std::time::Duration;

use openmediatransport::{Codec, FrameType, MediaFrame, Sender};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let width = 640_i32;
    let height = 360_i32;
    let stride = width * 2;
    let mut sender = Sender::create("Multiviewer Test Pattern", FrameType::VIDEO)?;
    println!("omt://127.0.0.1:{}/Multiviewer Test Pattern", sender.port());
    let mut phase = 0_u32;
    loop {
        sender.poll_accept()?;
        sender.poll_peer_metadata()?;
        let mut uyvy = vec![128_u8; (stride * height) as usize];
        for y in 0..height {
            for x in (0..width).step_by(2) {
                let index = (y * stride + x * 2) as usize;
                let bar = ((x + phase as i32 * 2) / 80).rem_euclid(8);
                let luma = (40 + bar * 24) as u8;
                uyvy[index] = luma;
                uyvy[index + 2] = luma;
                uyvy[index + 1] = 96 + (bar * 10) as u8;
                uyvy[index + 3] = 160 - (bar * 8) as u8;
            }
        }
        sender.send_video(MediaFrame {
            frame_type: FrameType::VIDEO,
            codec: Codec::Uyvy as i32,
            width,
            height,
            stride,
            data: uyvy,
            frame_rate_n: 30,
            frame_rate_d: 1,
            ..MediaFrame::default()
        })?;
        phase = phase.wrapping_add(1);
        if phase.is_multiple_of(30) {
            let stats = sender.statistics();
            eprintln!(
                "sent frames={} bytes={} subscribers={}",
                stats.frames,
                stats.bytes_sent,
                sender.video_subscriber_count()
            );
        }
        thread::sleep(Duration::from_millis(33));
    }
}
