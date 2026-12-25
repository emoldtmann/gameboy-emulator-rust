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
