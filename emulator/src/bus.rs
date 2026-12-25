#![allow(dead_code)]
use std::io;

use crate::{
    apu::Apu,
    boot::BootRom,
    buttons::Buttons,
    constants::{
        INTERRUPT_ENABLE_ADDRESS, INTERRUPT_REQUEST_ADDRESS, OAM_END_ADDRESS, OAM_START_ADDRESS,
        VRAM_END_ADDRESS, VRAM_START_ADDRESS,
    },
    gpu::{Gpu, DMA_ADDRESS},
    interrupts::Interrupts,
    ram::Ram,
    register::Register8,
    timer::Timer,
};

pub trait FetchWrite {
    fn fetch8(&mut self, address: u16) -> Result<u8, io::Error>;
    fn fetch16(&mut self, address: u16) -> Result<u16, io::Error>;
    fn write8(&mut self, address: u16, value: u8) -> std::io::Result<()>;
    fn write16(&mut self, address: u16, value: u16) -> std::io::Result<()>;
}

pub struct Bus<'a> {
    boot_rom: Option<BootRom>,
    boot_rom_enabled: Register8,
    cartridge: Box<dyn FetchWrite>,
    wram: Ram,
    hram: Ram,
    pub interrupts: Interrupts,
    pub gpu: Gpu<'a>,
    serial_transfer: Register8,
    serial_control: Register8,
    apu: Apu<'a>,
    null: u8,
    timer: Timer,
    pub buttons: Buttons,
}

const BOOT_ROM_START_ADDRESS: u16 = 0x0;
const BOOT_ROM_END_ADDRESS: u16 = 0xFF;

const ROM_START_ADDRESS: u16 = 0x0;
const ROM_END_ADDRESS: u16 = 0x7FFF;

const ERAM_START_ADDRESS: u16 = 0xA000;
const ERAM_END_ADDRESS: u16 = 0xBFFF;

const WRAM_START_ADDRESS: u16 = 0xC000;
const WRAM_END_ADDRESS: u16 = 0xDFFF;

const ECHO_WRAM_START_ADDRESS: u16 = 0xE000;
const ECHO_WRAM_END_ADDRESS: u16 = 0xFDFF;

const TIMER_START_ADDRESS: u16 = 0xFF04;
const TIMER_END_ADDRESS: u16 = 0xFF07;

const GPU_REGISTER_START_ADDRESS: u16 = 0xFF40;
const GPU_REGISTER_END_ADDRESS: u16 = 0xFF4B;

const APU_REGISTER_START_ADDRESS: u16 = 0xFF10;
const APU_REGISTER_END_ADDRESS: u16 = 0xFF3F;

const SERIAL_TRANSFER_REGISTER_ADDRESS: u16 = 0xFF01;
const SERIAL_CONTROL_REGISTER_ADDRESS: u16 = 0xFF02;

const HRAM_START_ADDRESS: u16 = 0xFF80;
const HRAM_END_ADDRESS: u16 = 0xFFFE;

const BUTTONS_REGISTER_ADDRESS: u16 = 0xFF00;

const BOOTROM_DISABLE_REGISTER_ADDRESS: u16 = 0xFF50;

impl<'a> Bus<'a> {
    pub fn new(
        cartridge: Box<dyn FetchWrite>,
        gpu: Gpu<'a>,
        apu: Apu<'a>,
        bootrom_path: Option<String>,
    ) -> Self {
        let wram = Ram::new(0x2000, WRAM_START_ADDRESS);
        let hram = Ram::new(0x7F, HRAM_START_ADDRESS);
        let serial_transfer = 0u8;
        let serial_control = 0u8;
        let boot_rom = match bootrom_path {
            Some(path) => Some(BootRom::new(path)),
            None => None,
        };

        Bus {
            boot_rom_enabled: if boot_rom.is_some() { 0 } else { 1 },
            boot_rom,
            cartridge,
            wram,
            hram,
            interrupts: Interrupts::new(),
            gpu,
            serial_control,
            serial_transfer,
            apu,
            null: 0,
            timer: Timer::new(),
            buttons: Buttons::new(),
        }
    }

    pub fn next(&mut self, clock_cycles: u8) {
        self.gpu.next(clock_cycles, &mut self.interrupts);
        self.apu.next(clock_cycles);
        self.timer.next(clock_cycles, &mut self.interrupts);
    }

    fn get_address_target(&mut self, address: u16) -> io::Result<&mut dyn FetchWrite> {
        match address {
            BOOT_ROM_START_ADDRESS..=BOOT_ROM_END_ADDRESS => {
                if self.get_boot_rom_enabled() && self.boot_rom.is_some() {
                    Ok(self.boot_rom.as_mut().unwrap())
                } else {
                    Ok(self.cartridge.as_mut())
                }
            }
            ROM_START_ADDRESS..=ROM_END_ADDRESS => Ok(self.cartridge.as_mut()),
            VRAM_START_ADDRESS..=VRAM_END_ADDRESS => Ok(&mut self.gpu),
            ERAM_START_ADDRESS..=ERAM_END_ADDRESS => Ok(self.cartridge.as_mut()),
            WRAM_START_ADDRESS..=WRAM_END_ADDRESS => Ok(&mut self.wram),
            OAM_START_ADDRESS..=OAM_END_ADDRESS => Ok(&mut self.gpu),
            HRAM_START_ADDRESS..=HRAM_END_ADDRESS => Ok(&mut self.hram),
            INTERRUPT_REQUEST_ADDRESS => Ok(&mut self.interrupts),
            INTERRUPT_ENABLE_ADDRESS => Ok(&mut self.interrupts),
            SERIAL_TRANSFER_REGISTER_ADDRESS => Ok(&mut self.serial_transfer),
            SERIAL_CONTROL_REGISTER_ADDRESS => Ok(&mut self.serial_control),
            BUTTONS_REGISTER_ADDRESS => Ok(&mut self.buttons),
            BOOTROM_DISABLE_REGISTER_ADDRESS => Ok(&mut self.boot_rom_enabled),
            GPU_REGISTER_START_ADDRESS..=GPU_REGISTER_END_ADDRESS => Ok(&mut self.gpu),
            APU_REGISTER_START_ADDRESS..=APU_REGISTER_END_ADDRESS => Ok(&mut self.apu),
            TIMER_START_ADDRESS..=TIMER_END_ADDRESS => Ok(&mut self.timer),
            _ => {
                self.null = 0xFF;
                Ok(&mut self.null)
            }
        }
    }

    fn get_boot_rom_enabled(&self) -> bool {
        self.boot_rom_enabled == 0
    }

    fn dma_transfer(&mut self, source_page: u8) -> io::Result<()> {
        let source = (source_page as u16) << 8;

        for offset in 0..0xA0 {
            let value = self.fetch8(source + offset)?;
            self.write8(OAM_START_ADDRESS + offset, value)?;
        }

        Ok(())
    }
}

impl<'a> FetchWrite for Bus<'a> {
    fn fetch8(&mut self, address: u16) -> io::Result<u8> {
        let address = resolve_echo(address);
        let target = self.get_address_target(address)?;

        target.fetch8(address)
    }

    fn fetch16(&mut self, address: u16) -> io::Result<u16> {
        let address = resolve_echo(address);
        let target = self.get_address_target(address)?;

        target.fetch16(address)
    }

    fn write8(&mut self, address: u16, value: u8) -> std::io::Result<()> {
        let address = resolve_echo(address);
        let target = self.get_address_target(address)?;
        target.write8(address, value)?;

        if address == DMA_ADDRESS {
            self.dma_transfer(value)?;
        }

        Ok(())
    }

    fn write16(&mut self, address: u16, value: u16) -> std::io::Result<()> {
        let address = resolve_echo(address);
        let target = self.get_address_target(address)?;
        target.write16(address, value)?;

        Ok(())
    }
}

fn resolve_echo(address: u16) -> u16 {
    match address {
        ECHO_WRAM_START_ADDRESS..=ECHO_WRAM_END_ADDRESS => {
            address - ECHO_WRAM_START_ADDRESS + WRAM_START_ADDRESS
        }
        _ => address,
    }
}
