const PULSE_WAVE_0: u8 = 0b00000001;
const PULSE_WAVE_1: u8 = 0b10000001;
const PULSE_WAVE_2: u8 = 0b10000111;
const PULSE_WAVE_3: u8 = 0b01111110;

const PULSE_WAVES: [u8; 4] = [PULSE_WAVE_0, PULSE_WAVE_1, PULSE_WAVE_2, PULSE_WAVE_3];

const PULSE_PERIOD_OVERFLOW: u16 = 2048;

const SWEEP_STEP_BITMASK: u8 = 0b111;
const SWEEP_DIRECTION_BITMASK: u8 = 1 << 3;
const SWEEP_PACE_BITMASK: u8 = 0b111 << 4;
const ENV_SWEEP_PACE_BITMASK: u8 = 0b111;
const ENV_DIR_BITMASK: u8 = 1 << 3;
const INITIAL_VOLUME_BITMASK: u8 = 0b1111 << 4;
const PERIOD_HIGH_BITMASK: u8 = 0b111;
const LENGTH_ENABLE_BITMASK: u8 = 1 << 6;
const TRIGGER_BITMASK: u8 = 1 << 7;
const INITIAL_LENGTH_BITMASK: u8 = 0b111111;
const WAVE_DUTY_BITMASK: u8 = 0b11 << 6;
const DAC_ENABLE_BITMASK: u8 = INITIAL_VOLUME_BITMASK | ENV_DIR_BITMASK;
const CLOCK_DIVIDER_BITMASK: u8 = 0b111;
const LFSR_WIDTH_BITMASK: u8 = 1 << 3;
const CLOCK_SHIFT_BITMASK: u8 = 0b1111 << 4;

enum Direction {
    Increase,
    Decrease,
}

struct ChannelEnvelope {
    initial_volume: u8,
    direction: Direction,
    sweep_pace: u8,
    timer: u8,
}

impl ChannelEnvelope {
    fn tick(&mut self, channel: &mut Channel) {
        if self.sweep_pace == 0 {
            return;
        }

        self.timer = self.timer.saturating_sub(1);
        if self.timer == 0 {
            self.timer = self.sweep_pace;
            channel.volume = match self.direction {
                Direction::Increase => (channel.volume + 1).min(15),
                Direction::Decrease => channel.volume.saturating_sub(1),
            };
        }
    }

    pub(super) fn set(&mut self, value: u8, channel: &mut Channel) {
        self.initial_volume = (value & INITIAL_VOLUME_BITMASK) >> 4;
        self.direction = if (value & ENV_DIR_BITMASK) != 0 {
            Direction::Increase
        } else {
            Direction::Decrease
        };

        self.sweep_pace = value & ENV_SWEEP_PACE_BITMASK;
        channel.dac_enabled = value & DAC_ENABLE_BITMASK != 0;
        if !channel.dac_enabled {
            channel.enabled = false;
        }
    }
}

struct ChannelLengthControl {
    enabled: bool,
    timer: u16,
}

impl ChannelLengthControl {
    pub(super) fn tick(&mut self, channel: &mut Channel) {
        if !self.enabled || self.timer == 0 {
            return;
        }

        self.timer -= 1;
        if self.timer == 0 {
            channel.enabled = false;
        }
    }
}

struct Channel {
    enabled: bool,
    dac_enabled: bool,
    volume: u8,
}

pub(super) struct PulseChannel {
    channel: Channel,
    length: ChannelLengthControl,
    envelope: ChannelEnvelope,
    waveform: u8,
    period: u16,
    duty_step: u8,
    timer: i32,
    sweep_step: u8,
    sweep_direction: Direction,
    sweep_pace: u8,
    sweep_timer: u8,
}

impl PulseChannel {
    pub(super) fn new() -> Self {
        Self {
            channel: Channel {
                enabled: false,
                dac_enabled: true,
                volume: 0,
            },
            length: ChannelLengthControl {
                enabled: false,
                timer: 0,
            },
            envelope: ChannelEnvelope {
                initial_volume: 15,
                direction: Direction::Increase,
                sweep_pace: 0,
                timer: 0,
            },
            duty_step: 0,
            period: 0,
            waveform: PULSE_WAVE_0,
            timer: 0,
            sweep_pace: 0,
            sweep_direction: Direction::Increase,
            sweep_step: 0,
            sweep_timer: 0,
        }
    }

    pub(super) fn sample(&self) -> f32 {
        if !self.channel.enabled {
            return 0.0;
        }

        let bit = (self.waveform >> (7 - self.duty_step)) & 1;
        let volume = self.channel.volume as f32 / 15.0;

        if bit == 1 {
            volume
        } else {
            -volume
        }
    }

    pub(super) fn tick(&mut self, cycles: u8) {
        self.timer -= cycles as i32;

        while self.timer <= 0 {
            self.timer += (PULSE_PERIOD_OVERFLOW - self.period) as i32 * 4;
            self.duty_step = (self.duty_step + 1) % 8;
        }
    }

    pub(super) fn tick_length(&mut self) {
        self.length.tick(&mut self.channel);
    }

    pub(super) fn tick_envelope(&mut self) {
        self.envelope.tick(&mut self.channel);
    }

    pub(super) fn tick_sweep(&mut self) {
        if self.sweep_pace == 0 {
            return;
        }

        self.sweep_timer = self.sweep_timer.saturating_sub(1);
        if self.sweep_timer != 0 {
            return;
        }
        self.sweep_timer = self.sweep_pace;

        if self.sweep_step != 0 && self.swept_period() < PULSE_PERIOD_OVERFLOW {
            self.period = self.swept_period();
        }
        // The hardware mutes the channel when the next step would overflow
        if self.swept_period() >= PULSE_PERIOD_OVERFLOW {
            self.channel.enabled = false;
        }
    }

    pub(super) fn set_envelope(&mut self, value: u8) {
        self.envelope.set(value, &mut self.channel);
    }

    pub(super) fn trigger(&mut self) {
        self.channel.enabled = self.channel.dac_enabled;
        self.channel.volume = self.envelope.initial_volume;
        self.timer = (PULSE_PERIOD_OVERFLOW - self.period) as i32 * 4;
        self.envelope.timer = self.envelope.sweep_pace;
        if self.length.timer == 0 {
            self.length.timer = 64;
        }

        self.sweep_timer = self.sweep_pace;
        if self.sweep_step != 0 && self.swept_period() >= PULSE_PERIOD_OVERFLOW {
            self.channel.enabled = false;
        }
    }

    pub(super) fn set_period_low(&mut self, value: u8) {
        self.period = (self.period & 0x700) | value as u16;
    }

    pub(super) fn set_period_high(&mut self, value: u8) {
        self.period = (self.period & 0x0FF) | (((value & PERIOD_HIGH_BITMASK) as u16) << 8);
        self.length.enabled = value & LENGTH_ENABLE_BITMASK != 0;
        if value & TRIGGER_BITMASK != 0 {
            self.trigger();
        }
    }

    pub(super) fn set_length(&mut self, value: u8) {
        self.waveform = PULSE_WAVES[((value & WAVE_DUTY_BITMASK) >> 6) as usize];
        self.length.timer = 64 - (value & INITIAL_LENGTH_BITMASK) as u16;
    }

    pub(super) fn set_sweep(&mut self, value: u8) {
        self.sweep_step = value & SWEEP_STEP_BITMASK;
        self.sweep_direction = if (value & SWEEP_DIRECTION_BITMASK) != 0 {
            Direction::Decrease
        } else {
            Direction::Increase
        };
        self.sweep_pace = (value & SWEEP_PACE_BITMASK) >> 4;
    }

    pub(super) fn is_enabled(&self) -> bool {
        self.channel.enabled
    }

    fn swept_period(&self) -> u16 {
        let delta = self.period >> self.sweep_step;
        match self.sweep_direction {
            Direction::Increase => self.period + delta,
            Direction::Decrease => self.period - delta,
        }
    }
}

pub(super) struct WaveChannel {
    channel: Channel,
    length: ChannelLengthControl,
    period: u16,
    timer: i32,
    pub(super) wave: [u8; 16],
    duty_step: u8,
}

impl WaveChannel {
    pub(super) fn new() -> Self {
        Self {
            channel: Channel {
                enabled: false,
                dac_enabled: true,
                volume: 0,
            },
            length: ChannelLengthControl {
                enabled: false,
                timer: 0,
            },
            period: 0,
            timer: 0,
            wave: [0; 16],
            duty_step: 0,
        }
    }

    pub(super) fn sample(&self) -> f32 {
        if !self.channel.enabled {
            return 0.0;
        }

        let byte = self.wave[(self.duty_step / 2) as usize];
        let nibble = if self.duty_step % 2 == 0 {
            byte >> 4
        } else {
            byte & 0x0F
        };

        let volume = match self.channel.volume {
            1 => 1.0,
            2 => 0.5,
            3 => 0.25,
            _ => 0.0,
        };

        (nibble as f32 / 7.5 - 1.0) * volume
    }

    pub(super) fn tick(&mut self, cycles: u8) {
        self.timer -= cycles as i32;

        while self.timer <= 0 {
            self.timer += (PULSE_PERIOD_OVERFLOW - self.period) as i32 * 2;
            self.duty_step = (self.duty_step + 1) % 32;
        }
    }

    pub(super) fn tick_length(&mut self) {
        self.length.tick(&mut self.channel);
    }

    pub(super) fn trigger(&mut self) {
        self.channel.enabled = self.channel.dac_enabled;
        self.duty_step = 0;
        self.timer = (PULSE_PERIOD_OVERFLOW - self.period) as i32 * 2;
        if self.length.timer == 0 {
            self.length.timer = 256;
        }
    }

    pub(super) fn set_period_low(&mut self, value: u8) {
        self.period = (self.period & 0x700) | value as u16;
    }

    pub(super) fn set_period_high(&mut self, value: u8) {
        self.period = (self.period & 0x0FF) | (((value & PERIOD_HIGH_BITMASK) as u16) << 8);
        self.length.enabled = value & LENGTH_ENABLE_BITMASK != 0;
        if value & TRIGGER_BITMASK != 0 {
            self.trigger();
        }
    }

    pub(super) fn set_length(&mut self, value: u8) {
        self.length.timer = 256 - value as u16;
    }

    pub(super) fn set_dac(&mut self, value: u8) {
        self.channel.dac_enabled = value >> 7 == 1;
        if !self.channel.dac_enabled {
            self.channel.enabled = false;
        }
    }

    pub(super) fn set_level(&mut self, value: u8) {
        self.channel.volume = (value >> 5) & 0b11;
    }

    pub(super) fn is_enabled(&self) -> bool {
        self.channel.enabled
    }
}

pub(super) struct NoiseChannel {
    channel: Channel,
    length: ChannelLengthControl,
    envelope: ChannelEnvelope,
    lfsr: u16,
    clock_divider: u8,
    lfsr_width: u8,
    clock_shift: u8,
    timer: i32,
}

impl NoiseChannel {
    pub(super) fn new() -> Self {
        Self {
            channel: Channel {
                enabled: false,
                dac_enabled: true,
                volume: 0,
            },
            length: ChannelLengthControl {
                enabled: false,
                timer: 0,
            },
            envelope: ChannelEnvelope {
                initial_volume: 15,
                direction: Direction::Increase,
                sweep_pace: 0,
                timer: 0,
            },
            lfsr: 0x7FFF,
            clock_divider: 0,
            lfsr_width: 15,
            clock_shift: 0,
            timer: 0,
        }
    }

    pub(super) fn sample(&self) -> f32 {
        if !self.channel.enabled {
            return 0.0;
        }

        let volume = self.channel.volume as f32 / 15.0;

        if self.lfsr & 1 == 0 {
            volume
        } else {
            -volume
        }
    }

    pub(super) fn tick(&mut self, cycles: u8) {
        self.timer -= cycles as i32;

        while self.timer <= 0 {
            self.timer += self.timer_period();
            self.step_lfsr();
        }
    }

    pub(super) fn tick_length(&mut self) {
        self.length.tick(&mut self.channel);
    }

    pub(super) fn tick_envelope(&mut self) {
        self.envelope.tick(&mut self.channel);
    }

    pub(super) fn set_envelope(&mut self, value: u8) {
        self.envelope.set(value, &mut self.channel);
    }

    pub(super) fn trigger(&mut self) {
        self.channel.enabled = self.channel.dac_enabled;
        self.channel.volume = self.envelope.initial_volume;
        self.envelope.timer = self.envelope.sweep_pace;
        if self.length.timer == 0 {
            self.length.timer = 64;
        }
        self.lfsr = 0x7FFF;
        self.timer = self.timer_period();
    }

    pub(super) fn set_length(&mut self, value: u8) {
        self.length.timer = 64 - (value & INITIAL_LENGTH_BITMASK) as u16;
    }

    pub(super) fn set_poly(&mut self, value: u8) {
        self.clock_divider = value & CLOCK_DIVIDER_BITMASK;
        self.lfsr_width = if value & LFSR_WIDTH_BITMASK == 0 {
            15
        } else {
            7
        };
        self.clock_shift = (value & CLOCK_SHIFT_BITMASK) >> 4;
    }

    pub(super) fn set_go(&mut self, value: u8) {
        self.length.enabled = value & LENGTH_ENABLE_BITMASK != 0;
        if value & TRIGGER_BITMASK != 0 {
            self.trigger();
        }
    }

    pub(super) fn is_enabled(&self) -> bool {
        self.channel.enabled
    }

    fn step_lfsr(&mut self) {
        let bit = (self.lfsr ^ (self.lfsr >> 1)) & 1;
        self.lfsr = (self.lfsr >> 1) | (bit << 14);

        if self.lfsr_width == 7 {
            self.lfsr = (self.lfsr & !(1 << 6)) | (bit << 6);
        }
    }

    fn timer_period(&self) -> i32 {
        let base = match self.clock_divider {
            0 => 8, // divider 0 counts as 0.5
            n => n as i32 * 16,
        };
        base << self.clock_shift
    }
}
