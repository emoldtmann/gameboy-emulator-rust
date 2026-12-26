use core::panic;
use std::io;

use crate::{
    bus::FetchWrite,
    constants::{OAM_END_ADDRESS, OAM_START_ADDRESS, VRAM_END_ADDRESS, VRAM_START_ADDRESS},
    interrupts::Interrupts,
    ram::Ram,
    register::Register8,
};

use self::registers::{Mode, LCDC, STAT};

mod registers;

pub const SCREEN_WIDTH: u8 = 160;
pub const SCREEN_HEIGHT: u8 = 144;
pub const SCREEN_PIXELS: usize = SCREEN_WIDTH as usize * SCREEN_HEIGHT as usize;

const OAM_CYCLES: u32 = 80;
const VRAM_CYCLES: u32 = 172;
const HBLANK_CYCLES: u32 = 204;
const SCANLINE_CYCLES: u32 = 456;

const VBLANK_START_LINE: u8 = 144;
const VBLANK_END_LINE: u8 = 153;

const LCDC_ADDRESS: u16 = 0xFF40;
const STAT_ADDRESS: u16 = 0xFF41;
const SCY_ADDRESS: u16 = 0xFF42;
const SCX_ADDRESS: u16 = 0xFF43;
const LY_ADDRESS: u16 = 0xFF44;
const LYC_ADDRESS: u16 = 0xFF45;
pub const DMA_ADDRESS: u16 = 0xFF46;
const BGP_ADDRESS: u16 = 0xFF47;
const OBP0_ADDRESS: u16 = 0xFF48;
const OBP1_ADDRESS: u16 = 0xFF49;
const WY_ADDRESS: u16 = 0xFF4A;
const WX_ADDRESS: u16 = 0xFF4B;

const TILE_DATA_BLOCK_0_ADDRESS: u16 = 0x8000;
const TILE_DATA_BLOCK_1_ADDRESS: u16 = 0x8800;
const TILE_DATA_BLOCK_2_ADDRESS: u16 = 0x9000;

const TILE_MAP_BLOCK_0_ADDRESS: u16 = 0x9800;
const TILE_MAP_BLOCK_1_ADDRESS: u16 = 0x9C00;

const TILE_LEN: u8 = 16;

#[repr(u8)]
#[derive(PartialEq, Clone, Copy, bytemuck::NoUninit)]
pub enum DmgColor {
    White,
    LightGrey,
    DarkGrey,
    Black,
}

pub trait Display {
    fn present(&mut self, frame_buffer: &[DmgColor; SCREEN_PIXELS]);
}

pub struct Gpu<'a> {
    display: &'a mut dyn Display,
    frame_buffer: [DmgColor; SCREEN_PIXELS],
    vram: Ram,
    oam: Ram,
    modeclock: u32,
    lcdc: LCDC,
    stat: STAT,
    scy: Register8,
    scx: Register8,
    ly: Register8,
    lyc: Register8,
    dma: Register8,
    bgp: Register8,
    obp0: Register8,
    obp1: Register8,
    wy: Register8,
    wx: Register8,
    selected_oam_objects: [u16; 10],
}

impl<'a> Gpu<'a> {
    pub fn new(display: &'a mut dyn Display) -> Self {
        let vram: Ram = Ram::new(0x2000, VRAM_START_ADDRESS);
        let oam: Ram = Ram::new(0xA0, OAM_START_ADDRESS);
        Gpu {
            frame_buffer: [DmgColor::White; SCREEN_PIXELS],
            display,
            vram,
            oam,
            modeclock: 0,
            lcdc: LCDC::new(),
            stat: STAT::new(),
            scy: 0,
            scx: 0,
            ly: 0,
            lyc: 0,
            dma: 0,
            bgp: 0,
            obp0: 0,
            obp1: 0,
            wy: 0,
            wx: 0,
            selected_oam_objects: [0x0; 10],
        }
    }
    fn get_address_target(&mut self, address: u16) -> io::Result<&mut dyn FetchWrite> {
        match address {
            VRAM_START_ADDRESS..=VRAM_END_ADDRESS => Ok(&mut self.vram),
            OAM_START_ADDRESS..=OAM_END_ADDRESS => Ok(&mut self.oam),
            LCDC_ADDRESS => Ok(&mut self.lcdc),
            STAT_ADDRESS => Ok(&mut self.stat),
            SCY_ADDRESS => Ok(&mut self.scy),
            SCX_ADDRESS => Ok(&mut self.scx),
            LY_ADDRESS => Ok(&mut self.ly),
            LYC_ADDRESS => Ok(&mut self.lyc),
            DMA_ADDRESS => Ok(&mut self.dma),
            BGP_ADDRESS => Ok(&mut self.bgp),
            OBP0_ADDRESS => Ok(&mut self.obp0),
            OBP1_ADDRESS => Ok(&mut self.obp1),
            WY_ADDRESS => Ok(&mut self.wy),
            WX_ADDRESS => Ok(&mut self.wx),
            _ => panic!("Address violation: {:#X}", address),
        }
    }

    pub fn next(&mut self, cycles: u8, interrupts: &mut Interrupts) {
        if !self.lcdc.get_lcd_enable() {
            self.modeclock = 0;
            self.ly = 0;
            self.stat.set_mode(Mode::HBlank);
            return;
        }

        self.modeclock += cycles as u32;

        match self.stat.get_mode() {
            Mode::ScanOam => {
                if self.modeclock >= OAM_CYCLES {
                    self.modeclock = self.modeclock % OAM_CYCLES;
                    self.stat.set_mode(Mode::ScanVram);
                }
            }
            Mode::ScanVram => {
                if self.modeclock >= VRAM_CYCLES {
                    self.modeclock = self.modeclock % VRAM_CYCLES;
                    self.stat.set_mode(Mode::HBlank);

                    if self.stat.get_mode_hblank_interrupt() {
                        interrupts.set_lcd_stat_request(true);
                    }
                }
            }
            Mode::HBlank => {
                if self.modeclock >= HBLANK_CYCLES {
                    self.modeclock = self.modeclock % HBLANK_CYCLES;

                    self.render_line();
                    self.ly = self.ly.wrapping_add(1);

                    if self.ly == VBLANK_START_LINE {
                        self.stat.set_mode(Mode::VBlank);
                        self.present_image();

                        interrupts.set_v_blank_request(true);

                        if self.stat.get_mode_vblank_interrupt() {
                            interrupts.set_lcd_stat_request(true);
                        }
                    } else {
                        self.stat.set_mode(Mode::ScanOam);
                        if self.stat.get_mode_oam_interrupt() {
                            interrupts.set_lcd_stat_request(true);
                        }
                    }
                }
            }
            Mode::VBlank => {
                if self.modeclock >= SCANLINE_CYCLES {
                    self.modeclock = self.modeclock % SCANLINE_CYCLES;
                    self.ly = self.ly.wrapping_add(1);

                    if self.ly > VBLANK_END_LINE {
                        self.stat.set_mode(Mode::ScanOam);
                        self.ly = 0;

                        if self.stat.get_mode_oam_interrupt() {
                            interrupts.set_lcd_stat_request(true);
                        }
                    }
                }
            }
        }

        self.update_lyc(interrupts);
    }

    fn present_image(&mut self) {
        self.display.present(&self.frame_buffer);
    }

    fn render_line(&mut self) {
        if !self.lcdc.get_lcd_enable() {
            return;
        }

        self.select_oam_objects();

        for x in 0u8..160 {
            self.render_pixel(x, self.ly);
        }
    }

    fn select_oam_objects(&mut self) {
        let mut selected_objects: [(u16, u8); 10] = [(0, 0); 10];
        let mut num_obj = 0;

        for address in (OAM_START_ADDRESS..OAM_END_ADDRESS).step_by(4) {
            if num_obj > 9 {
                break;
            }

            let obj_size = if self.lcdc.get_obj_size() { 16 } else { 8 };
            let y_position = self.oam.fetch8(address).unwrap();
            let x_position = self.oam.fetch8(address + 1).unwrap();
            if self.ly as i32 >= (y_position as i32 - 16)
                && (self.ly as i32) < (y_position as i32 - 16 + obj_size)
            {
                selected_objects[num_obj] = (address, x_position);
                num_obj += 1;
            }
        }
        selected_objects[..num_obj].sort_by_key(|o| o.1);

        self.selected_oam_objects = selected_objects.map(|o| o.0);
    }

    fn render_pixel(&mut self, x: u8, y: u8) {
        let (mut color, color_index) = self
            .get_win_color(x, y)
            .unwrap_or_else(|| self.get_bg_color(x, y));

        if self.lcdc.get_obj_enable() {
            color = self.get_obj_color(x, y, color, color_index);
        }

        self.frame_buffer[x as usize + (y as usize * SCREEN_WIDTH as usize)] = color;
    }

    fn get_obj_color(&mut self, x: u8, y: u8, color: DmgColor, bg_index: u16) -> DmgColor {
        for address in self.selected_oam_objects {
            if address == 0x0 {
                break;
            }

            let y_position = self.oam.fetch8(address).unwrap() as i32 - 16;
            let x_position = self.oam.fetch8(address + 1).unwrap() as i32 - 8;
            let mut tile_index = self.oam.fetch8(address + 2).unwrap();
            let attrs = self.oam.fetch8(address + 3).unwrap();

            let obp_0 = (1 << 4) & attrs == 0;
            let flip_x = (1 << 5) & attrs != 0;
            let flip_y = (1 << 6) & attrs != 0;
            let bg_win_over_obj = (1 << 7) & attrs != 0;
            let is_large_obj = self.lcdc.get_obj_size();
            let height = if is_large_obj { 15 } else { 7 };

            if x as i32 >= x_position
                && (x as i32) < x_position + 8
                && y as i32 >= y_position
                && (y as i32) <= y_position + height
            {
                let mut line_x = x as i32 - x_position;
                let mut line_y = y as i32 - y_position;

                if flip_x {
                    line_x = 7 - line_x;
                }
                if flip_y {
                    line_y = height - line_y;
                }
                if is_large_obj {
                    tile_index &= 0xFE;
                    /*
                    if flip_y {
                        tile_index &= 0xFE;
                    } else {
                        tile_index |= 1;
                    }
                    */
                }
                let tile_address =
                    TILE_DATA_BLOCK_0_ADDRESS + (tile_index as u16 * TILE_LEN as u16);

                let line_address = tile_address + (line_y * 2) as u16;
                let tile_line = self.vram.fetch16(line_address).unwrap();

                let obj_color = self.get_line_pixel_color(tile_line, line_x as u8);
                if obj_color != 0 {
                    if bg_win_over_obj && bg_index != 0 {
                        return color;
                    }
                    return self.get_obj_palette_color(obj_color, obp_0);
                }
            }
        }

        color
    }

    fn get_bg_color(&mut self, x: u8, y: u8) -> (DmgColor, u16) {
        if !self.lcdc.get_priority() {
            return (DmgColor::White, 0);
        }
        let tile_index = self.get_bg_tile_index(x, y);
        let pixel_x = ((x as u32 + self.scx as u32) % 8) as u8;
        let pixel_y = ((y as u32 + self.scy as u32) % 8) as u8;

        let line_pixels = self.get_bg_tile_line(tile_index, pixel_y);
        let pixel_color = self.get_line_pixel_color(line_pixels, pixel_x);

        (self.get_bg_palette_color(pixel_color), pixel_color)
    }

    fn get_win_color(&mut self, x: u8, y: u8) -> Option<(DmgColor, u16)> {
        if !self.lcdc.get_window_enable() {
            return None;
        }

        let tile_index = self.get_win_tile_index(x, y)?;

        let pixel_x = ((x as u32 + 7 - self.wx as u32) % 8) as u8;
        let pixel_y = ((y - self.wy) as u32 % 8) as u8;

        let line_pixels = self.get_bg_tile_line(tile_index, pixel_y);
        let pixel_color = self.get_line_pixel_color(line_pixels, pixel_x);

        Some((self.get_bg_palette_color(pixel_color), pixel_color))
    }

    fn get_bg_tile_line(&mut self, tile_index: u8, line: u8) -> u16 {
        let addressing_mode = self.lcdc.get_bg_characters();
        let tile_address = match addressing_mode {
            true => TILE_DATA_BLOCK_0_ADDRESS + (tile_index as u16 * TILE_LEN as u16),
            false => {
                if tile_index <= 127 {
                    TILE_DATA_BLOCK_2_ADDRESS + (tile_index as u16 * TILE_LEN as u16)
                } else {
                    TILE_DATA_BLOCK_1_ADDRESS + ((tile_index & 0x7F) as u16 * TILE_LEN as u16)
                }
            }
        };

        let line_address = tile_address + (line as u16 * 2);
        self.vram.fetch16(line_address).unwrap()
    }

    fn get_bg_tile_index(&mut self, x: u8, y: u8) -> u8 {
        let bg_x = (x as u32 + self.scx as u32) % 256;
        let bg_y = (y as u32 + self.scy as u32) % 256;

        let tile_x = bg_x / 8;
        let tile_y = bg_y / 8;

        let tile_no = (tile_y as u16 * 32) + (tile_x as u16);

        let tile_map_block = self.lcdc.get_bg_area();
        let address = match tile_map_block {
            true => TILE_MAP_BLOCK_1_ADDRESS + tile_no,
            false => TILE_MAP_BLOCK_0_ADDRESS + tile_no,
        };

        self.vram.fetch8(address).unwrap()
    }

    fn get_win_tile_index(&mut self, x: u8, y: u8) -> Option<u8> {
        if x + 7 < self.wx || y < self.wy {
            return None;
        }

        let win_x = x + 7 - self.wx;
        let win_y = y - self.wy;

        let tile_x = win_x / 8;
        let tile_y = win_y / 8;

        let tile_no = (tile_y as u16 * 32) + (tile_x as u16);

        let tile_map_block = self.lcdc.get_window_area();
        let address = match tile_map_block {
            true => TILE_MAP_BLOCK_1_ADDRESS + tile_no,
            false => TILE_MAP_BLOCK_0_ADDRESS + tile_no,
        };

        Some(self.vram.fetch8(address).unwrap())
    }

    fn get_line_pixel_color(&self, line: u16, line_x: u8) -> u16 {
        let msb = (line >> (15 - line_x as u16)) & 1;
        let lsb = (line >> (7 - line_x as u16)) & 1;

        let color = lsb | (msb << 1);

        color
    }

    fn get_bg_palette_color(&self, color: u16) -> DmgColor {
        let palette_color = (self.bgp >> (color * 2)) & 0b11;

        match palette_color {
            0 => DmgColor::White,
            1 => DmgColor::LightGrey,
            2 => DmgColor::DarkGrey,
            3 => DmgColor::Black,
            _ => panic!("Unsupported color value"),
        }
    }

    fn get_obj_palette_color(&self, color: u16, obp_0: bool) -> DmgColor {
        let palette = if obp_0 { self.obp0 } else { self.obp1 };
        let palette_color = (palette >> (color * 2)) & 0b11;

        match palette_color {
            0 => DmgColor::White,
            1 => DmgColor::LightGrey,
            2 => DmgColor::DarkGrey,
            3 => DmgColor::Black,
            _ => panic!("Unsupported color value"),
        }
    }

    fn update_lyc(&mut self, interrupts: &mut Interrupts) {
        let matches = self.ly == self.lyc;
        let is_new = matches && !self.stat.get_lyc_coincidence();

        if is_new && self.stat.get_lyc_coincidence_interrupt() {
            interrupts.set_lcd_stat_request(true);
        }
        self.stat.set_lyc_match(matches);
    }
}

impl<'a> FetchWrite for Gpu<'a> {
    fn fetch8(&mut self, address: u16) -> Result<u8, std::io::Error> {
        let target = self.get_address_target(address)?;

        target.fetch8(address)
    }

    fn fetch16(&mut self, address: u16) -> Result<u16, std::io::Error> {
        let target = self.get_address_target(address)?;

        target.fetch16(address)
    }

    fn write8(&mut self, address: u16, value: u8) -> std::io::Result<()> {
        let target = self.get_address_target(address)?;

        target.write8(address, value)
    }

    fn write16(&mut self, address: u16, value: u16) -> std::io::Result<()> {
        let target = self.get_address_target(address)?;

        target.write16(address, value)
    }
}
