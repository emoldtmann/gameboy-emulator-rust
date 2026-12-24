use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    ops::BitOr,
    path::{Path, PathBuf},
    str::FromStr,
};

use crate::{bus::FetchWrite, ram::Ram};

const ERAM_ADDRESS_OFFSET: u16 = 0xA000;

const ENABLE_RAM_VALUE: u8 = 0x0A;
const ROM_BANK_SIZE: u16 = 0x4000;
const RAM_BANK_SIZE: u16 = 0x2000;

enum CartridgeFeature {
    Ram = 0x1,
    Battery = 0x2,
    Timer = 0x4,
    Rumble = 0x8,
    Sensor = 0x10,
}

type CartridgeFeatureFlag = u8;

impl BitOr for CartridgeFeature {
    type Output = CartridgeFeatureFlag;

    fn bitor(self, rhs: Self) -> Self::Output {
        (self as u8) | (rhs as u8)
    }
}

impl BitOr<CartridgeFeature> for u8 {
    type Output = CartridgeFeatureFlag;

    fn bitor(self, rhs: CartridgeFeature) -> Self::Output {
        self | (rhs as u8)
    }
}

enum CartridgeVariant {
    ROM(CartridgeFeatureFlag),
    MBC1(CartridgeFeatureFlag),
    MBC2(CartridgeFeatureFlag),
    MMM01(CartridgeFeatureFlag),
    MBC3(CartridgeFeatureFlag),
    MBC5(CartridgeFeatureFlag),
    MBC6,
    MBC7(CartridgeFeatureFlag),
}

impl CartridgeVariant {
    fn new(value: u8) -> Self {
        match value {
            0x0 => CartridgeVariant::ROM(0x0),
            0x1 => CartridgeVariant::MBC1(0x0),
            0x2 => CartridgeVariant::MBC1(CartridgeFeature::Ram as u8),
            0x3 => CartridgeVariant::MBC1(CartridgeFeature::Ram | CartridgeFeature::Battery),
            0x5 => CartridgeVariant::MBC2(0x0),
            0x6 => CartridgeVariant::MBC2(CartridgeFeature::Battery as u8),
            0x8 => CartridgeVariant::ROM(CartridgeFeature::Ram as u8),
            0x9 => CartridgeVariant::ROM(CartridgeFeature::Ram | CartridgeFeature::Battery),
            0xB => CartridgeVariant::MMM01(0x0),
            0xC => CartridgeVariant::MMM01(CartridgeFeature::Ram as u8),
            0xD => CartridgeVariant::MMM01(CartridgeFeature::Ram | CartridgeFeature::Battery),
            0xF => CartridgeVariant::MBC3(CartridgeFeature::Timer | CartridgeFeature::Battery),
            0x10 => CartridgeVariant::MBC3(
                CartridgeFeature::Timer | CartridgeFeature::Ram | CartridgeFeature::Battery,
            ),
            0x11 => CartridgeVariant::MBC3(0x0),
            0x12 => CartridgeVariant::MBC3(CartridgeFeature::Ram as u8),
            0x13 => CartridgeVariant::MBC3(CartridgeFeature::Ram | CartridgeFeature::Battery),
            0x19 => CartridgeVariant::MBC5(0x0),
            0x1A => CartridgeVariant::MBC5(CartridgeFeature::Ram as u8),
            0x1B => CartridgeVariant::MBC5(CartridgeFeature::Ram | CartridgeFeature::Battery),
            0x1C => CartridgeVariant::MBC5(CartridgeFeature::Rumble as u8),
            0x1D => CartridgeVariant::MBC5(CartridgeFeature::Rumble | CartridgeFeature::Ram),
            0x1E => CartridgeVariant::MBC5(
                CartridgeFeature::Rumble | CartridgeFeature::Ram | CartridgeFeature::Battery,
            ),
            0x20 => CartridgeVariant::MBC6,
            0x22 => CartridgeVariant::MBC7(
                CartridgeFeature::Sensor
                    | CartridgeFeature::Rumble
                    | CartridgeFeature::Ram
                    | CartridgeFeature::Battery,
            ),
            _ => CartridgeVariant::ROM(0x0),
        }
    }
}

pub trait Cartridge: FetchWrite {}

pub fn new_cartridge(path: &Path) -> Box<dyn FetchWrite> {
    let mut file = File::open(path).unwrap();
    let file_size = file.metadata().unwrap().len() as usize;
    let mut rom = Ram::new(file_size, 0);
    file.read_exact(&mut rom.buffer).unwrap();
    let header = CartridgeHeader::new(&mut file);

    return match header.version {
        CartridgeVariant::ROM(_) => Box::new(RomCartridge::new(header, &mut file)),
        CartridgeVariant::MBC1(_) => Box::new(MBC1Cartridge::new(header, &mut file, path)),
        _ => panic!("Unsupported cartridge variant: "),
    };
}

pub struct CartridgeHeader {
    pub title: String,
    version: CartridgeVariant,
    rom_size: u8,
    ram_size: u8,
    destination_code: u8,
    old_licensee_code: u8,
    mask_rom_number: u8,
    checksum: u8,
    rom_bank_count: u8,
}

impl CartridgeHeader {
    fn new(file: &mut File) -> Self {
        let mut buffer = [0u8; 0x1B];
        file.seek(SeekFrom::Start(0x0134)).unwrap();
        file.read_exact(&mut buffer).unwrap();
        file.seek(SeekFrom::Start(0)).unwrap();

        println!("{:#x}", buffer[0x13]);

        //let title = std::str::from_utf8(&buffer[0x0..=0xF]).unwrap();

        CartridgeHeader {
            title: String::from_str("lel").unwrap(),
            version: CartridgeVariant::new(buffer[0x13]),
            rom_size: buffer[0x14],
            ram_size: buffer[0x15],
            destination_code: buffer[0x16],
            old_licensee_code: buffer[0x17],
            mask_rom_number: buffer[0x18],
            checksum: buffer[0x19],
            rom_bank_count: CartridgeHeader::get_rom_bank_count(buffer[0x14]),
        }
    }

    fn get_rom_bank_count(size: u8) -> u8 {
        match size {
            0x0 => 2,
            0x1 => 4,
            0x2 => 8,
            0x3 => 16,
            0x4 => 32,
            0x5 => 64,
            0x6 => 128,
            0x52 => 72,
            0x53 => 80,
            0x54 => 96,
            _ => 0,
        }
    }

    fn get_ram_byte_count(&self) -> usize {
        match self.ram_size {
            0x2 => 0x2000,
            0x3 => 0x8000,
            _ => 0,
        }
    }

    fn has_battery(&self) -> bool {
        matches!(self.version, CartridgeVariant::MBC1(f) if f & CartridgeFeature::Battery as u8 != 0)
    }
}

pub struct RomCartridge {
    pub header: CartridgeHeader,
    rom: Ram,
    eram: Ram,
    enable_ram: bool,
}

impl RomCartridge {
    pub fn new(header: CartridgeHeader, file: &mut File) -> Self {
        let mut rom = Ram::new(0x8000, 0);
        file.read_exact(&mut rom.buffer).unwrap();

        RomCartridge {
            rom,
            eram: Ram::new(0x2000, ERAM_ADDRESS_OFFSET),
            enable_ram: false,
            header,
        }
    }
}

impl FetchWrite for RomCartridge {
    fn fetch8(&mut self, address: u16) -> io::Result<u8> {
        if address < ERAM_ADDRESS_OFFSET {
            self.rom.fetch8(address)
        } else {
            self.eram.fetch8(address)
        }
    }

    fn fetch16(&mut self, address: u16) -> io::Result<u16> {
        if address < ERAM_ADDRESS_OFFSET {
            self.rom.fetch16(address)
        } else {
            self.eram.fetch16(address)
        }
    }

    fn write8(&mut self, address: u16, value: u8) -> std::io::Result<()> {
        match address {
            a if a < 0x2000 => {
                if value == ENABLE_RAM_VALUE {
                    self.enable_ram = true;
                } else {
                    self.enable_ram = false;
                }
            }
            a if a >= 0x2000 && a < ERAM_ADDRESS_OFFSET => {
                return Ok(());
            }
            _ => {
                if self.enable_ram {
                    self.eram.write8(address, value)?;
                }
            }
        }

        Ok(())
    }

    fn write16(&mut self, address: u16, value: u16) -> std::io::Result<()> {
        if address < ERAM_ADDRESS_OFFSET {
            panic!("Cannot write to cartridge ROM!")
        }

        self.eram.write16(address, value)?;

        Ok(())
    }
}

impl Cartridge for RomCartridge {}

pub struct MBC1Cartridge {
    pub header: CartridgeHeader,
    rom: Ram,
    eram: Ram,
    enable_ram: bool,
    rom_bank_number: u8,
    ram_bank_number: u8,
    rom_banking_mode: bool,
    rom_bank_offset: u32,
    save_path: Option<PathBuf>,
}

impl MBC1Cartridge {
    pub fn new(header: CartridgeHeader, file: &mut File, rom_path: &Path) -> Self {
        let file_size = file.metadata().unwrap().len() as usize;
        let mut rom = Ram::new(file_size, 0);
        let mut eram = Ram::new(header.get_ram_byte_count(), ERAM_ADDRESS_OFFSET);
        let save_path = header.has_battery().then(|| rom_path.with_extension("sav"));

        if let Some(Ok(save)) = save_path.as_ref().map(std::fs::read) {
            let len = save.len().min(eram.buffer.len());
            eram.buffer[..len].copy_from_slice(&save[..len]);
        }

        file.read_exact(&mut rom.buffer).unwrap();

        MBC1Cartridge {
            rom,
            eram,
            enable_ram: false,
            header,
            rom_bank_number: 1,
            ram_bank_number: 1,
            rom_banking_mode: true,
            rom_bank_offset: 0 as u32,
            save_path,
        }
    }

    fn set_rom_bank_nr(&mut self, number: u8) {
        self.rom_bank_number = number;

        let bank = if number & 0x1f != 0 {
            number
        } else {
            number | 1
        };

        let bank = bank & (self.header.rom_bank_count - 1);
        let bank = (bank as i32) - 1;

        let rom_offset = ROM_BANK_SIZE as i32 * bank;

        self.rom_bank_offset = rom_offset as u32;
    }

    fn ram_index(&self, address: u16) -> Option<usize> {
        if !self.enable_ram || self.eram.buffer.is_empty() {
            return None;
        }

        let bank = if self.rom_banking_mode {
            0
        } else {
            self.ram_bank_number as usize
        };
        let index = bank * RAM_BANK_SIZE as usize + (address - ERAM_ADDRESS_OFFSET) as usize;

        Some(index % self.eram.buffer.len())
    }
}

impl FetchWrite for MBC1Cartridge {
    fn fetch8(&mut self, address: u16) -> io::Result<u8> {
        if address < 0x4000 {
            self.rom.fetch8(address)
        } else if address < ERAM_ADDRESS_OFFSET {
            self.rom.fetch8_big(address as u32 + self.rom_bank_offset)
        } else {
            Ok(self
                .ram_index(address)
                .map_or(0xFF, |index| self.eram.buffer[index]))
        }
    }

    fn fetch16(&mut self, address: u16) -> io::Result<u16> {
        if address < 0x4000 {
            self.rom.fetch16(address)
        } else if address < ERAM_ADDRESS_OFFSET {
            self.rom.fetch16_big(address as u32 + self.rom_bank_offset)
        } else {
            Ok(u16::from_le_bytes([
                self.fetch8(address)?,
                self.fetch8(address + 1)?,
            ]))
        }
    }

    fn write8(&mut self, address: u16, value: u8) -> std::io::Result<()> {
        match address {
            a if a < 0x2000 => {
                self.enable_ram = value & 0x0F == ENABLE_RAM_VALUE;
            }
            a if a >= 0x2000 && a < 0x4000 => {
                let mut bank_nr = value & 0x1F;

                let bank_count = (self.header.rom_size as u16 / ROM_BANK_SIZE) as u8;
                if bank_nr > bank_count {
                    bank_nr -= bank_count;
                }
                let current = self.rom_bank_number & !0x1F;
                self.set_rom_bank_nr(current | bank_nr);
            }
            a if a >= 0x4000 && a < 0x6000 => {
                self.ram_bank_number = value & 0x3;
                let current = self.rom_bank_number & !0x60;
                self.set_rom_bank_nr(current | ((value << 5) & 0x60));
            }
            a if a >= 0x6000 && a < 0x8000 => {
                self.rom_banking_mode = value & 1 == 0;
            }
            _ => {
                if self.enable_ram {
                    if let Some(index) = self.ram_index(address) {
                        self.eram.buffer[index] = value;
                    }
                }
            }
        }

        Ok(())
    }

    fn write16(&mut self, address: u16, value: u16) -> std::io::Result<()> {
        let [low, high] = value.to_le_bytes();
        self.write8(address, low)?;
        self.write8(address + 1, high)
    }
}

impl Cartridge for MBC1Cartridge {}

impl Drop for MBC1Cartridge {
    fn drop(&mut self) {
        if let Some(path) = &self.save_path {
            if let Err(error) = std::fs::write(path, &self.eram.buffer) {
                eprintln!("Could not write {}: {}", path.display(), error);
            }
        }
    }
}
