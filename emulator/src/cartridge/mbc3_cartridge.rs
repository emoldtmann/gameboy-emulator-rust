use std::{
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
};

use crate::{
    bus::FetchWrite,
    cartridge::{
        Cartridge, CartridgeHeader, ENABLE_RAM_VALUE, ERAM_ADDRESS_OFFSET, RAM_BANK_SIZE,
        ROM_BANK_SIZE,
    },
    ram::Ram,
};

pub struct MBC3Cartridge {
    pub header: CartridgeHeader,
    rom: Ram,
    eram: Ram,
    enable_ram: bool,
    ram_bank_number: u8,
    rom_bank_offset: u32,
    save_path: Option<PathBuf>,
}

impl MBC3Cartridge {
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

        MBC3Cartridge {
            rom,
            eram,
            enable_ram: false,
            header,
            ram_bank_number: 0,
            rom_bank_offset: ROM_BANK_SIZE as u32,
            save_path,
        }
    }

    fn set_rom_bank_nr(&mut self, number: u8) {
        let bank = number.max(1) & (self.header.rom_bank_count - 1);
        self.rom_bank_offset = bank as u32 * ROM_BANK_SIZE as u32;
    }

    fn ram_index(&self, address: u16) -> Option<usize> {
        if !self.enable_ram || self.eram.buffer.is_empty() {
            return None;
        }

        if self.ram_bank_number > 3 {
            return None;
        }
        let bank = self.ram_bank_number as usize;
        let index = bank * RAM_BANK_SIZE as usize + (address - ERAM_ADDRESS_OFFSET) as usize;

        Some(index % self.eram.buffer.len())
    }
}

impl FetchWrite for MBC3Cartridge {
    fn fetch8(&mut self, address: u16) -> io::Result<u8> {
        if address < 0x4000 {
            self.rom.fetch8(address)
        } else if address < ERAM_ADDRESS_OFFSET {
            self.rom
                .fetch8_big((address - ROM_BANK_SIZE) as u32 + self.rom_bank_offset)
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
            self.rom
                .fetch16_big((address - ROM_BANK_SIZE) as u32 + self.rom_bank_offset)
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
            a if a < 0x4000 => self.set_rom_bank_nr(value & 0x7F),
            a if a < 0x6000 => self.ram_bank_number = value & 0x0F,
            a if a < 0x8000 => {} // clock latch, not supported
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

impl Cartridge for MBC3Cartridge {}

impl Drop for MBC3Cartridge {
    fn drop(&mut self) {
        if let Some(path) = &self.save_path {
            if let Err(error) = std::fs::write(path, &self.eram.buffer) {
                eprintln!("Could not write {}: {}", path.display(), error);
            }
        }
    }
}
