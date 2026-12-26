use emulator::gpu::Display;
use emulator::gpu::DmgColor;
use emulator::gpu::SCREEN_HEIGHT;
use emulator::gpu::SCREEN_PIXELS;
use emulator::gpu::SCREEN_WIDTH;
use sdl2::pixels::PixelFormatEnum;
use sdl2::render::{Canvas, Texture};
use sdl2::video::Window;

const BYTES_PER_PIXEL: usize = 3;
pub struct Sdl2Display {
    canvas: Canvas<Window>,
    texture: Texture,
    rgb_buffer: [[u8; BYTES_PER_PIXEL]; SCREEN_PIXELS],
}

impl Sdl2Display {
    pub fn new(sdl: &sdl2::Sdl) -> Self {
        let video_subsystem = sdl.video().unwrap();

        let window = video_subsystem
            .window("rust gameboy emulator", 1000, 800)
            .position_centered()
            .resizable()
            .build()
            .unwrap();

        let canvas = window.into_canvas().build().unwrap();
        let texture = canvas
            .create_texture_streaming(
                PixelFormatEnum::RGB24,
                SCREEN_WIDTH as u32,
                SCREEN_HEIGHT as u32,
            )
            .unwrap();

        Sdl2Display {
            canvas,
            texture,
            rgb_buffer: [[0xFF; BYTES_PER_PIXEL]; SCREEN_PIXELS],
        }
    }
}

impl Display for Sdl2Display {
    fn present(&mut self, frame_buffer: &[DmgColor; SCREEN_PIXELS]) {
        for (rgb, dmg_color) in self.rgb_buffer.iter_mut().zip(frame_buffer) {
            let shade = match dmg_color {
                DmgColor::Black => 0x00,
                DmgColor::DarkGrey => 0x55,
                DmgColor::LightGrey => 0xAB,
                DmgColor::White => 0xFF,
            };
            rgb.fill(shade);
        }

        self.texture
            .update(
                None,
                self.rgb_buffer.as_flattened(),
                SCREEN_WIDTH as usize * 3,
            )
            .unwrap();
        self.canvas.copy(&self.texture, None, None).unwrap();
        self.canvas.present();
    }
}
