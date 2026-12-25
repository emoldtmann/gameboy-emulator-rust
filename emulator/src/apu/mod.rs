use crate::{
    apu::channel::{NoiseChannel, PulseChannel, WaveChannel},
    bus::FetchWrite,
    constants::SYSCLK_FREQ,
};

const AUD1SWEEP_ADDRESS: u16 = 0xFF10;
const AUD1LEN_ADDRESS: u16 = 0xFF11;
const AUD1ENV_ADDRESS: u16 = 0xFF12;
const AUD1LOW_ADDRESS: u16 = 0xFF13;
const AUD1HIGH_ADDRESS: u16 = 0xFF14;
const AUD2LEN_ADDRESS: u16 = 0xFF16;
const AUD2ENV_ADDRESS: u16 = 0xFF17;
const AUD2LOW_ADDRESS: u16 = 0xFF18;
const AUD2HIGH_ADDRESS: u16 = 0xFF19;
const AUD3ENA_ADDRESS: u16 = 0xFF1A;
const AUD3LEN_ADDRESS: u16 = 0xFF1B;
const AUD3LEVEL_ADDRESS: u16 = 0xFF1C;
const AUD3LOW_ADDRESS: u16 = 0xFF1D;
const AUD3HIGH_ADDRESS: u16 = 0xFF1E;
const AUD4LEN_ADDRESS: u16 = 0xFF20;
const AUD4ENV_ADDRESS: u16 = 0xFF21;
const AUD4POLY_ADDRESS: u16 = 0xFF22;
const AUD4GO_ADDRESS: u16 = 0xFF23;

const AUDVOL_ADDRESS: u16 = 0xFF24;
const AUDTERM_ADDRESS: u16 = 0xFF25;
const AUDENA_ADDRESS: u16 = 0xFF26;

const WAVE_START_ADDRESS: u16 = 0xFF30;
const WAVE_END_ADDRESS: u16 = 0xFF3F;

const FRAME_SEQUENCER_CYCLES: u32 = 8192;

mod channel;

pub trait AudioOutput {
    fn sample_rate(&self) -> u32;
    fn push_sample(&mut self, left: f32, right: f32);
}

pub struct Apu<'a> {
    output: &'a mut dyn AudioOutput,
    sample_timer: u32,
    frame_timer: u32,
    frame_step: u8,
    channel_1: PulseChannel,
    channel_2: PulseChannel,
    channel_3: WaveChannel,
    channel_4: NoiseChannel,
    audena: u8,
    audterm: u8,
    audvol: u8,
}

impl<'a> Apu<'a> {
    pub fn new(output: &'a mut dyn AudioOutput) -> Self {
        let channel_1 = PulseChannel::new();
        let channel_2 = PulseChannel::new();
        let channel_3 = WaveChannel::new();
        let channel_4 = NoiseChannel::new();

        Apu {
            output,
            sample_timer: 0,
            frame_timer: 0,
            frame_step: 0,
            channel_1,
            channel_2,
            channel_3,
            channel_4,
            audena: 0,
            audterm: 0,
            audvol: 0,
        }
    }

    pub fn next(&mut self, cycles: u8) {
        self.channel_1.tick(cycles);
        self.channel_2.tick(cycles);
        self.channel_3.tick(cycles);
        self.channel_4.tick(cycles);

        // 512 Hz: length and envelope
        self.frame_timer += cycles as u32;
        while self.frame_timer >= FRAME_SEQUENCER_CYCLES {
            self.frame_timer -= FRAME_SEQUENCER_CYCLES;
            self.tick_frame_sequencer();
        }

        // 44100 Hz: audio output
        self.sample_timer += cycles as u32 * self.output.sample_rate();
        self.mix();
    }

    fn mix(&mut self) {
        while self.sample_timer >= SYSCLK_FREQ as u32 {
            self.sample_timer -= SYSCLK_FREQ as u32;

            let sample_1 = self.channel_1.sample() * 0.1;
            let sample_2 = self.channel_2.sample() * 0.1;
            let sample_3 = self.channel_3.sample() * 0.1;
            let sample_4 = self.channel_4.sample() * 0.1;

            let right_1 = (1 & self.audterm) as f32 * sample_1;
            let right_2 = ((1 << 1 & self.audterm) >> 1) as f32 * sample_2;
            let right_3 = ((1 << 2 & self.audterm) >> 2) as f32 * sample_3;
            let right_4 = ((1 << 3 & self.audterm) >> 3) as f32 * sample_4;
            let left_1 = ((1 << 4 & self.audterm) >> 4) as f32 * sample_1;
            let left_2 = ((1 << 5 & self.audterm) >> 5) as f32 * sample_2;
            let left_3 = ((1 << 6 & self.audterm) >> 6) as f32 * sample_3;
            let left_4 = ((1 << 7 & self.audterm) >> 7) as f32 * sample_4;

            let sum_right = right_1 + right_2 + right_3 + right_4;
            let sum_left = left_1 + left_2 + left_3 + left_4;

            let volume_right = ((self.audvol & 0b111) + 1) as f32 / 8.0;
            let volume_left = (((self.audvol >> 4) & 0b111) + 1) as f32 / 8.0;

            self.output
                .push_sample(sum_left * volume_left, sum_right * volume_right);
        }
    }

    fn tick_frame_sequencer(&mut self) {
        if self.frame_step % 2 == 0 {
            self.channel_1.tick_length();
            self.channel_2.tick_length();
            self.channel_3.tick_length();
            self.channel_4.tick_length();
        }
        if self.frame_step == 7 {
            self.channel_1.tick_envelope();
            self.channel_2.tick_envelope();
            self.channel_4.tick_envelope();
        }
        if self.frame_step == 2 || self.frame_step == 6 {
            self.channel_1.tick_sweep();
        }

        self.frame_step = (self.frame_step + 1) % 8;
    }

    fn set_enabled(&mut self, value: u8) {
        self.audena = value & 0x80;
        if self.audena == 0 {
            let wave = self.channel_3.wave; // wave RAM survives power off
            self.channel_1 = PulseChannel::new();
            self.channel_2 = PulseChannel::new();
            self.channel_3 = WaveChannel::new();
            self.channel_3.wave = wave;
            self.channel_4 = NoiseChannel::new();
            self.audterm = 0;
            self.audvol = 0;
        }
    }

    fn status(&self) -> u8 {
        self.audena
        | 0x70 // unused bits read as 1
        | self.channel_1.is_enabled() as u8
        | (self.channel_2.is_enabled() as u8) << 1
        | (self.channel_3.is_enabled() as u8) << 2
        | (self.channel_4.is_enabled() as u8) << 3
    }
}

impl<'a> FetchWrite for Apu<'a> {
    fn fetch8(&mut self, address: u16) -> Result<u8, std::io::Error> {
        Ok(match address {
            AUDVOL_ADDRESS => self.audvol,
            AUDTERM_ADDRESS => self.audterm,
            AUDENA_ADDRESS => self.status(),
            _ => 0xFF,
        })
    }

    fn fetch16(&mut self, address: u16) -> Result<u16, std::io::Error> {
        panic!("16 Bit operations unsupported")
    }

    fn write8(&mut self, address: u16, value: u8) -> std::io::Result<()> {
        match address {
            AUD1LEN_ADDRESS => self.channel_1.set_length(value),
            AUD1ENV_ADDRESS => self.channel_1.set_envelope(value),
            AUD1LOW_ADDRESS => self.channel_1.set_period_low(value),
            AUD1HIGH_ADDRESS => self.channel_1.set_period_high(value),
            AUD1SWEEP_ADDRESS => self.channel_1.set_sweep(value),
            AUD2LEN_ADDRESS => self.channel_2.set_length(value),
            AUD2ENV_ADDRESS => self.channel_2.set_envelope(value),
            AUD2LOW_ADDRESS => self.channel_2.set_period_low(value),
            AUD2HIGH_ADDRESS => self.channel_2.set_period_high(value),
            AUD3LEN_ADDRESS => self.channel_3.set_length(value),
            AUD3LOW_ADDRESS => self.channel_3.set_period_low(value),
            AUD3HIGH_ADDRESS => self.channel_3.set_period_high(value),
            AUD3ENA_ADDRESS => self.channel_3.set_dac(value),
            AUD3LEVEL_ADDRESS => self.channel_3.set_level(value),
            AUD4LEN_ADDRESS => self.channel_4.set_length(value),
            AUD4ENV_ADDRESS => self.channel_4.set_envelope(value),
            AUD4POLY_ADDRESS => self.channel_4.set_poly(value),
            AUD4GO_ADDRESS => self.channel_4.set_go(value),
            AUDVOL_ADDRESS => self.audvol = value,
            AUDTERM_ADDRESS => self.audterm = value,
            AUDENA_ADDRESS => self.set_enabled(value),
            WAVE_START_ADDRESS..=WAVE_END_ADDRESS => {
                let offset = address - WAVE_START_ADDRESS;
                self.channel_3.wave[offset as usize] = value
            }
            _ => {}
        }

        Ok(())
    }

    fn write16(&mut self, address: u16, value: u16) -> std::io::Result<()> {
        panic!("16 Bit operations unsupported")
    }
}
