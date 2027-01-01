use embassy_futures::yield_now;
use embassy_rp::{
    Peri,
    adc::{Adc, Blocking, Channel},
    bind_interrupts, clocks,
    gpio::{AnyPin, Flex, Level, Pull},
    i2c::{self, I2c},
    pac::{self, resets::regs::Peripherals},
    peripherals::{
        I2C0, PIN_0, PIN_4, PIN_5, PIN_12, PIN_13, PIN_16, PIN_18, PIN_19, PWM_SLICE0, SPI0, UART0,
    },
    pwm::{self, Pwm},
    spi::{self, Spi},
    uart::{self, Uart},
};
use embassy_time::{Duration, Instant, Timer, with_timeout};
use microrust::{
    Action, LED, Mode, Network, TEMPERATURE, Value, Vm,
    peripherals::{self, MAX_TRANSFER},
};

bind_interrupts!(struct I2cIrq {
    I2C0_IRQ => i2c::InterruptHandler<I2C0>;
});

#[cfg(feature = "pico2w")]
type Led = Option<crate::network::Station>;
#[cfg(not(feature = "pico2w"))]
type Led = embassy_rp::gpio::Output<'static>;

enum I2cOp<'a> {
    Probe,
    Read(Option<u8>, &'a mut [u8]),
    Write(&'a [u8]),
}

pub struct Hardware {
    pub led: Led,
    pub led_on: bool,
    pub adc: Adc<'static, Blocking>,
    pub channels: [Channel<'static>; 4],
    pub digital: [Option<Peri<'static, AnyPin>>; 23],
    pub gp0: Peri<'static, PIN_0>,
    pub gp4: Peri<'static, PIN_4>,
    pub gp5: Peri<'static, PIN_5>,
    pub gp12: Peri<'static, PIN_12>,
    pub gp13: Peri<'static, PIN_13>,
    pub gp16: Peri<'static, PIN_16>,
    pub gp18: Peri<'static, PIN_18>,
    pub gp19: Peri<'static, PIN_19>,
    pub spi: Peri<'static, SPI0>,
    pub uart: Peri<'static, UART0>,
    pub slice: Peri<'static, PWM_SLICE0>,
    pub i2c: Peri<'static, I2C0>,
}

// Reborrow typed tokens each session so GPIO and alternate functions cannot alias.
pub struct Board<'d> {
    pub led: &'d mut Led,
    led_on: &'d mut bool,
    adc: &'d mut Adc<'static, Blocking>,
    channels: &'d mut [Channel<'static>; 4],
    digital: [Option<Flex<'d>>; 23],
    modes: [Option<Mode>; 23],
    gp0: Option<Peri<'d, PIN_0>>,
    gp4: Option<Peri<'d, PIN_4>>,
    gp5: Option<Peri<'d, PIN_5>>,
    gp12: Option<Peri<'d, PIN_12>>,
    gp13: Option<Peri<'d, PIN_13>>,
    gp16: Option<Peri<'d, PIN_16>>,
    gp18: Option<Peri<'d, PIN_18>>,
    gp19: Option<Peri<'d, PIN_19>>,
    spi: Peri<'d, SPI0>,
    uart: Peri<'d, UART0>,
    spi_hz: Option<u32>,
    uart_baud: Option<u32>,
    slice: Option<Peri<'d, PWM_SLICE0>>,
    pwm: Option<(Pwm<'d>, pwm::Config)>,
    i2c: Peri<'d, I2C0>,
    bus: bool,
}

fn reset(set: fn(&mut Peripherals, bool)) -> bool {
    let mut mask = Peripherals::default();
    set(&mut mask, true);
    pac::RESETS.reset().modify(|r| set(r, true));
    pac::RESETS.reset().modify(|r| set(r, false));
    let end = Instant::now() + Duration::from_millis(1);
    while pac::RESETS.reset_done().read().0 & mask.0 == 0 {
        if Instant::now() >= end {
            return false;
        }
    }
    true
}

impl Hardware {
    pub fn session(&mut self) -> Board<'_> {
        Board {
            led: &mut self.led,
            led_on: &mut self.led_on,
            adc: &mut self.adc,
            channels: &mut self.channels,
            digital: self
                .digital
                .each_mut()
                .map(|pin| pin.as_mut().map(|p| Flex::new(p.reborrow()))),
            modes: [None; 23],
            gp0: Some(self.gp0.reborrow()),
            gp4: Some(self.gp4.reborrow()),
            gp5: Some(self.gp5.reborrow()),
            gp12: Some(self.gp12.reborrow()),
            gp13: Some(self.gp13.reborrow()),
            gp16: Some(self.gp16.reborrow()),
            gp18: Some(self.gp18.reborrow()),
            gp19: Some(self.gp19.reborrow()),
            spi: self.spi.reborrow(),
            uart: self.uart.reborrow(),
            spi_hz: None,
            uart_baud: None,
            slice: Some(self.slice.reborrow()),
            pwm: None,
            i2c: self.i2c.reborrow(),
            bus: false,
        }
    }
}

impl Board<'_> {
    pub async fn stop(&mut self) -> Result<(), &'static str> {
        if let Some((driver, config)) = &mut self.pwm {
            config.compare_a = 0;
            driver.set_config(config);
            // Buffered compare changes apply on wrap, even at very low rates.
            driver.set_counter(config.top);
        }
        // An interrupted transfer may still have queued bytes. Reset before reuse.
        if self.spi_hz.is_some() && {
            let status = pac::SPI0.sr().read();
            status.bsy() || status.rne()
        } {
            reset(Peripherals::set_spi0);
        }
        if self.uart_baud.is_some() && pac::UART0.uartfr().read().busy() {
            reset(Peripherals::set_uart0);
        }
        if self.bus {
            if let Some(pin) = &mut self.gp4 {
                Flex::new(pin.reborrow()).set_as_input();
            }
            if let Some(pin) = &mut self.gp5 {
                Flex::new(pin.reborrow()).set_as_input();
            }
        }
        #[cfg(feature = "pico2w")]
        if let Some(station) = self.led.as_mut() {
            station.disconnect().await?;
        }
        Ok(())
    }

    pub async fn release(mut self) -> Result<(), &'static str> {
        let result = self.stop().await;
        if self.uart_baud.is_some() {
            reset(Peripherals::set_uart0);
        }
        if self.spi_hz.is_some() {
            reset(Peripherals::set_spi0);
        }
        for mut pin in [
            self.gp12.map(Flex::new),
            self.gp13.map(Flex::new),
            self.gp16.map(Flex::new),
            self.gp18.map(Flex::new),
            self.gp19.map(Flex::new),
        ]
        .into_iter()
        .flatten()
        .chain(self.digital.into_iter().flatten())
        {
            pin.set_as_input();
            pin.set_pull(Pull::None);
        }
        result
    }

    async fn led_write(&mut self, on: bool) -> Result<(), &'static str> {
        #[cfg(not(feature = "pico2w"))]
        self.led.set_level(Level::from(on));
        #[cfg(feature = "pico2w")]
        {
            let led = self.led.as_mut().ok_or("CYW43 LED unavailable")?;
            with_timeout(Duration::from_millis(500), led.control.gpio_set(0, on))
                .await
                .map_err(|_| "CYW43 LED timed out")?;
        }
        *self.led_on = on;
        Ok(())
    }

    fn configure(&mut self, id: u8, mode: Mode) -> Result<(), &'static str> {
        let slot = self.digital.get_mut(id as usize).ok_or("invalid GPIO")?;
        if slot.is_none() {
            *slot = match id {
                0 => self.gp0.take().map(Flex::new),
                4 if !self.bus => self.gp4.take().map(Flex::new),
                5 if !self.bus => self.gp5.take().map(Flex::new),
                12 if self.uart_baud.is_none() => self.gp12.take().map(Flex::new),
                13 if self.uart_baud.is_none() => self.gp13.take().map(Flex::new),
                16 if self.spi_hz.is_none() => self.gp16.take().map(Flex::new),
                18 if self.spi_hz.is_none() => self.gp18.take().map(Flex::new),
                19 if self.spi_hz.is_none() => self.gp19.take().map(Flex::new),
                _ => None,
            };
        }
        let pin = slot
            .as_mut()
            .ok_or("GPIO already in use by PWM, I2C, SPI or UART; use :reset")?;
        pin.set_as_input();
        pin.set_pull(match mode {
            Mode::PullUp => Pull::Up,
            Mode::PullDown => Pull::Down,
            _ => Pull::None,
        });
        if mode == Mode::Output {
            pin.set_low();
            pin.set_as_output();
        }
        self.modes[id as usize] = Some(mode);
        Ok(())
    }

    fn pwm_start(&mut self, hz: u32) -> Result<(), &'static str> {
        let (divider, top) = peripherals::pwm_timing(clocks::clk_sys_freq(), hz)?;
        let mut config = pwm::Config::default();
        config.divider = divider.into();
        config.top = top;
        if let Some((driver, previous)) = &mut self.pwm {
            driver.set_config(&config);
            *previous = config;
        } else {
            let gp0 = self.gp0.take().ok_or("GP0 already in use; use :reset")?;
            let slice = self.slice.take().ok_or("PWM slice unavailable")?;
            self.pwm = Some((Pwm::new_output_a(slice, gp0, config.clone()), config));
        }
        Ok(())
    }

    async fn i2c_transfer(&mut self, addr: u8, op: I2cOp<'_>) -> Result<bool, &'static str> {
        if !self.bus {
            return Err("create I2C first");
        }
        peripherals::address(i32::from(addr))?;
        let sda = self.gp4.as_mut().ok_or("GP4 in use")?;
        let scl = self.gp5.as_mut().ok_or("GP5 in use")?;
        let mut config = i2c::Config::default();
        config.frequency = 100_000;
        config.sda_pullup = false;
        config.scl_pullup = false;
        // Reinitializing clears any transaction cancelled by Ctrl-C or a timeout.
        let mut bus = I2c::new_async(
            self.i2c.reborrow(),
            scl.reborrow(),
            sda.reborrow(),
            I2cIrq,
            config,
        );
        let probe = matches!(op, I2cOp::Probe);
        // 256 bytes need over 23 ms on the wire, before any clock stretching.
        let timeout = match &op {
            I2cOp::Read(_, buf) if buf.len() > 2 => 50,
            I2cOp::Write(buf) if buf.len() > 2 => 50,
            _ => 25,
        };
        let result = with_timeout(Duration::from_millis(timeout), async {
            match op {
                I2cOp::Probe => bus.read_async(addr, &mut [0]).await,
                I2cOp::Read(None, buf) => bus.read_async(addr, buf).await,
                I2cOp::Read(Some(reg), buf) => bus.write_read_async(addr, [reg], buf).await,
                I2cOp::Write(buf) => bus.write_async(addr, buf.iter().copied()).await,
            }
        })
        .await
        .map_err(|_| "I2C timeout; check wiring and pull-ups")?;
        match result {
            Ok(()) => Ok(true),
            Err(i2c::Error::Abort(i2c::AbortReason::NoAcknowledge)) if probe => Ok(false),
            Err(i2c::Error::Abort(i2c::AbortReason::NoAcknowledge)) => {
                Err("I2C device did not acknowledge")
            }
            Err(i2c::Error::Abort(i2c::AbortReason::ArbitrationLoss)) => {
                Err("I2C arbitration lost")
            }
            Err(_) => Err("I2C transfer failed"),
        }
    }

    fn spi_start(&mut self, hz: u32) -> Result<(), &'static str> {
        peripherals::spi_hz(hz as i32)?;
        let (Some(sck), Some(tx), Some(rx)) = (&mut self.gp18, &mut self.gp19, &mut self.gp16)
        else {
            return Err("GP16, GP18 or GP19 already in use; use :reset");
        };
        if !reset(Peripherals::set_spi0) {
            return Err("SPI reset timeout");
        }
        let mut config = spi::Config::default();
        config.frequency = hz;
        Spi::new_blocking(
            self.spi.reborrow(),
            sck.reborrow(),
            tx.reborrow(),
            rx.reborrow(),
            config,
        );
        self.spi_hz = Some(hz);
        Ok(())
    }

    async fn spi_transfer(&mut self, bytes: &mut [u8]) -> Result<(), &'static str> {
        let hz = self.spi_hz.ok_or("create SPI first")?;
        let port = pac::SPI0;
        if !port.cr1().read().sse() {
            self.spi_start(hz)?;
        }
        // Poll the configured controller directly so every FIFO wait is cancellable.
        with_timeout(Duration::from_millis(300), async {
            for byte in bytes {
                while !port.sr().read().tnf() {
                    yield_now().await;
                }
                port.dr().write(|w| w.set_data(u16::from(*byte)));
                while !port.sr().read().rne() {
                    yield_now().await;
                }
                *byte = port.dr().read().data() as u8;
            }
            while port.sr().read().bsy() {
                yield_now().await;
            }
        })
        .await
        .map_err(|_| "SPI timeout")
    }

    fn uart_start(&mut self, baud: u32) -> Result<(), &'static str> {
        peripherals::uart_baud(baud as i32)?;
        let (Some(tx), Some(rx)) = (&mut self.gp12, &mut self.gp13) else {
            return Err("GP12 or GP13 already in use; use :reset");
        };
        if !reset(Peripherals::set_uart0) {
            return Err("UART reset timeout");
        }
        let mut config = uart::Config::default();
        // Embassy 0.10 can round a 6-bit fraction to 64 without carrying into IBRD.
        let clock = 8 * clocks::clk_peri_freq();
        let divisor = clock / baud;
        config.baudrate = if divisor % 128 == 127 {
            clock / (divisor + 1)
        } else {
            baud
        };
        Uart::new_blocking(self.uart.reborrow(), tx.reborrow(), rx.reborrow(), config);
        self.uart_baud = Some(baud);
        Ok(())
    }

    fn uart_ready(&mut self) -> Result<u32, &'static str> {
        let baud = self.uart_baud.ok_or("create UART first")?;
        if !pac::UART0.uartcr().read().uarten() {
            self.uart_start(baud)?;
        }
        Ok(baud)
    }

    fn uart_read(&mut self) -> Result<Value, &'static str> {
        self.uart_ready()?;
        if pac::UART0.uartfr().read().rxfe() {
            return Ok(Value::Int(-1));
        }
        let word = pac::UART0.uartdr().read();
        if word.oe() {
            Err("UART overrun")
        } else if word.be() {
            Err("UART break")
        } else if word.pe() {
            Err("UART parity error")
        } else if word.fe() {
            Err("UART framing error")
        } else {
            Ok(Value::Int(i32::from(word.data())))
        }
    }

    async fn uart_write(&mut self, bytes: &[u8]) -> Result<(), &'static str> {
        let baud = self.uart_ready()?;
        let wire_ms = (bytes.len() as u32 * 10_000).div_ceil(baud);
        let port = pac::UART0;
        with_timeout(Duration::from_millis(u64::from(wire_ms + 100)), async {
            for &byte in bytes {
                while port.uartfr().read().txff() {
                    Timer::after_micros(100).await;
                }
                port.uartdr().write(|w| w.set_data(byte));
            }
            while port.uartfr().read().busy() {
                Timer::after_micros(100).await;
            }
        })
        .await
        .map_err(|_| "UART transmit timeout")
    }

    pub async fn perform(&mut self, action: Action, vm: &mut Vm) -> Result<Value, &'static str> {
        match action {
            Action::Print(_) => return Err("output belongs to the console"),
            Action::Network(op) => {
                #[cfg(feature = "pico2w")]
                if let Some(station) = self.led.as_mut() {
                    return station.perform(op, vm).await;
                }
                return match op {
                    Network::Available | Network::Connected => Ok(Value::Bool(false)),
                    Network::Disconnect => Ok(Value::Unit),
                    _ => Err("Wi-Fi requires a Pico 2 W with a working CYW43"),
                };
            }
            Action::Sleep(ms) => Timer::after_millis(ms as u64).await,
            Action::SleepUs(us) => Timer::after_micros(u64::from(us)).await,
            Action::ClockHz => return Ok(Value::Int(clocks::clk_sys_freq() as i32)),
            Action::Millis => return Ok(Value::Int(Instant::now().as_millis() as i32)),
            Action::Micros => return Ok(Value::Int(Instant::now().as_micros() as i32)),
            Action::Pwm(hz) => {
                self.pwm_start(hz)?;
                return Ok(Value::Pwm);
            }
            Action::Duty(duty) => {
                let (driver, config) = self.pwm.as_mut().ok_or("create PWM first")?;
                config.compare_a = peripherals::pwm_compare(config.top, duty)?;
                driver.set_config(config);
            }
            Action::I2c => {
                if self.gp4.is_none() || self.gp5.is_none() {
                    return Err("GP4 or GP5 already in use; use :reset");
                }
                self.bus = true;
                return Ok(Value::I2c);
            }
            Action::I2cRead(addr, reg) => {
                let mut byte = [0];
                self.i2c_transfer(addr, I2cOp::Read(Some(reg), &mut byte))
                    .await?;
                return Ok(Value::Int(i32::from(byte[0])));
            }
            Action::I2cWrite(addr, reg, data) => {
                self.i2c_transfer(addr, I2cOp::Write(&[reg, data])).await?;
            }
            Action::I2cProbe(addr) => {
                return self.i2c_transfer(addr, I2cOp::Probe).await.map(Value::Bool);
            }
            Action::I2cReadInto(addr, reg, buffer) => {
                let mut data = [0; MAX_TRANSFER];
                let bytes = &mut data[..vm.buffer_len(buffer)?];
                self.i2c_transfer(addr, I2cOp::Read(reg, bytes)).await?;
                vm.write_buffer(buffer, bytes)?;
            }
            Action::I2cWriteFrom(addr, buffer) => {
                let mut data = [0; MAX_TRANSFER];
                let len = vm.read_buffer(buffer, &mut data)?;
                self.i2c_transfer(addr, I2cOp::Write(&data[..len])).await?;
            }
            Action::Spi(hz) => {
                self.spi_start(hz)?;
                return Ok(Value::Spi);
            }
            Action::SpiByte(byte) => {
                let mut data = [byte];
                self.spi_transfer(&mut data).await?;
                return Ok(Value::Int(i32::from(data[0])));
            }
            Action::SpiBuffer(buffer, transfer) => {
                let mut data = [0; MAX_TRANSFER];
                let len = vm.read_buffer(buffer, &mut data)?;
                self.spi_transfer(&mut data[..len]).await?;
                if transfer {
                    vm.write_buffer(buffer, &data[..len])?;
                }
            }
            Action::Uart(baud) => {
                self.uart_start(baud)?;
                return Ok(Value::Uart);
            }
            Action::UartRead => return self.uart_read(),
            Action::UartWrite(byte) => self.uart_write(&[byte]).await?,
            Action::UartWriteFrom(buffer) => {
                let mut data = [0; MAX_TRANSFER];
                let len = vm.read_buffer(buffer, &mut data)?;
                self.uart_write(&data[..len]).await?;
            }
            Action::Configure(id, mode) => {
                if mode != Mode::Analog {
                    self.configure(id, mode)?;
                }
                return Ok(Value::Pin(id, mode));
            }
            Action::Read(LED, _) => return Ok(Value::Bool(*self.led_on)),
            Action::Read(id, Mode::Analog) => {
                let index = match id {
                    26..=28 => (id - 26) as usize,
                    TEMPERATURE => 3,
                    _ => return Err("invalid ADC channel"),
                };
                let n = self
                    .adc
                    .blocking_read(&mut self.channels[index])
                    .map_err(|_| "ADC conversion failed")?;
                return Ok(Value::Int(i32::from(n)));
            }
            Action::Read(id, mode) => {
                let pin = self
                    .digital
                    .get(id as usize)
                    .and_then(Option::as_ref)
                    .ok_or("invalid GPIO")?;
                if self.modes[id as usize] != Some(mode) {
                    return Err("pin mode changed");
                }
                return Ok(Value::Bool(if mode == Mode::Output {
                    pin.is_set_high()
                } else {
                    pin.is_high()
                }));
            }
            Action::Write(LED, state) => self.led_write(state.unwrap_or(!*self.led_on)).await?,
            Action::Write(id, state) => {
                let pin = self
                    .digital
                    .get_mut(id as usize)
                    .and_then(Option::as_mut)
                    .ok_or("invalid GPIO")?;
                if self.modes[id as usize] != Some(Mode::Output) {
                    return Err("pin mode changed");
                }
                pin.set_level(Level::from(state.unwrap_or(!pin.is_set_high())));
            }
        }
        Ok(Value::Unit)
    }
}
