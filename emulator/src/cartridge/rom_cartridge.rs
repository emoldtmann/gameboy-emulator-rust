use std::{
    fs::File,
    io::{self, Read},
};

use crate::{
    bus::FetchWrite,
    cartridge::{Cartridge, CartridgeHeader, ENABLE_RAM_VALUE, ERAM_ADDRESS_OFFSET},
    ram::Ram,
};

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
