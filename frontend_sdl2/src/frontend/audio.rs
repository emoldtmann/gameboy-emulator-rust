use std::sync::mpsc::{sync_channel, Receiver, SyncSender};

use emulator::apu::AudioOutput;
use sdl2::audio::{AudioCallback, AudioDevice, AudioSpecDesired};

const SAMPLE_RATE: i32 = 44100;
const BUFFERED_FRAMES: usize = 2048;

type Frame = [f32; 2];

struct Playback {
    frames: Receiver<Frame>,
    last: Frame,
}

impl AudioCallback for Playback {
    type Channel = f32;

    fn callback(&mut self, out: &mut [f32]) {
        let (chunks, _) = out.as_chunks_mut::<2>();
        for frame in chunks {
            // Repeat the last frame if the emulator is too slow
            if let Ok(next) = self.frames.try_recv() {
                self.last = next;
            }
            frame.copy_from_slice(&self.last);
        }
    }
}

pub struct Sdl2Audio {
    device: AudioDevice<Playback>,
    frames: SyncSender<Frame>,
}

impl Sdl2Audio {
    pub fn new(sdl: &sdl2::Sdl) -> Self {
        let (sender, receiver) = sync_channel(BUFFERED_FRAMES);
        let desired_spec = AudioSpecDesired {
            freq: Some(SAMPLE_RATE),
            channels: Some(2),
            samples: Some(1024),
        };
        let device = sdl
            .audio()
            .unwrap()
            .open_playback(None, &desired_spec, |_| Playback {
                frames: receiver,
                last: [0.0; 2],
            })
            .unwrap();
        device.resume();
        Self {
            device,
            frames: sender,
        }
    }
}

impl AudioOutput for Sdl2Audio {
    fn sample_rate(&self) -> u32 {
        self.device.spec().freq as u32
    }

    fn push_sample(&mut self, left: f32, right: f32) {
        // Blocks while the buffer is full, so the audio device paces the emulator
        let _ = self.frames.send([left, right]);
    }
}
