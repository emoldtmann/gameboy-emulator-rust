use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    ops::BitOr,
    path::Path,
    str::FromStr,
};

use crate::{
    bus::FetchWrite,
    cartridge::{
        mbc1_cartridge::MBC1Cartridge, mbc3_cartridge::MBC3Cartridge, rom_cartridge::RomCartridge,
    },
    ram::Ram,
};

const ERAM_ADDRESS_OFFSET: u16 = 0xA000;

const ENABLE_RAM_VALUE: u8 = 0x0A;
const ROM_BANK_SIZE: u16 = 0x4000;
const RAM_BANK_SIZE: u16 = 0x2000;

mod mbc1_cartridge;
mod mbc3_cartridge;
mod rom_cartridge;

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

#[derive(Debug)]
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

impl std::fmt::Display for CartridgeVariant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self)
    }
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
        CartridgeVariant::MBC3(_) => Box::new(MBC3Cartridge::new(header, &mut file, path)),
        _ => panic!("Unsupported cartridge variant: {}", header.version),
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

        let title = std::str::from_utf8(&buffer[0x0..=0xF]).unwrap();

        CartridgeHeader {
            title: String::from_str(title).unwrap(),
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
        matches!(self.version, CartridgeVariant::MBC1(f) | CartridgeVariant::MBC3(f) if f & CartridgeFeature::Battery as u8 != 0)
    }
}
