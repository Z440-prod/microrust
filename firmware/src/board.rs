use embassy_rp::{
    Peri,
    adc::{Adc, Blocking, Channel},
    bind_interrupts, clocks,
    gpio::{AnyPin, Flex, Level, Pull},
    i2c::{self, I2c},
    peripherals::{I2C0, PIN_0, PIN_4, PIN_5, PWM_SLICE0},
    pwm::{self, Pwm},
};
use embassy_time::{Duration, Instant, Timer, with_timeout};
use microrust::{Action, LED, Mode, TEMPERATURE, Value, peripherals};

bind_interrupts!(struct I2cIrq {
    I2C0_IRQ => i2c::InterruptHandler<I2C0>;
});

#[cfg(feature = "pico2w")]
type Led = Option<cyw43::Control<'static>>;
#[cfg(not(feature = "pico2w"))]
type Led = embassy_rp::gpio::Output<'static>;

pub struct Hardware {
    pub led: Led,
    pub led_on: bool,
    pub adc: Adc<'static, Blocking>,
    pub channels: [Channel<'static>; 4],
    pub digital: [Option<Peri<'static, AnyPin>>; 23],
    pub gp0: Peri<'static, PIN_0>,
    pub gp4: Peri<'static, PIN_4>,
    pub gp5: Peri<'static, PIN_5>,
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
    slice: Option<Peri<'d, PWM_SLICE0>>,
    pwm: Option<(Pwm<'d>, pwm::Config)>,
    i2c: Peri<'d, I2C0>,
    bus: bool,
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
            slice: Some(self.slice.reborrow()),
            pwm: None,
            i2c: self.i2c.reborrow(),
            bus: false,
        }
    }
}

impl Board<'_> {
    pub fn stop(&mut self) {
        if let Some((driver, config)) = &mut self.pwm {
            config.compare_a = 0;
            driver.set_config(config);
            // Buffered compare changes apply on wrap, even at very low rates.
            driver.set_counter(config.top);
        }
        if self.bus {
            if let Some(pin) = &mut self.gp4 {
                Flex::new(pin.reborrow()).set_as_input();
            }
            if let Some(pin) = &mut self.gp5 {
                Flex::new(pin.reborrow()).set_as_input();
            }
        }
    }

    pub fn release(mut self) {
        self.stop();
        for pin in self.digital.iter_mut().flatten() {
            pin.set_as_input();
            pin.set_pull(Pull::None);
        }
    }

    async fn led_write(&mut self, on: bool) -> Result<(), &'static str> {
        #[cfg(not(feature = "pico2w"))]
        self.led.set_level(Level::from(on));
        #[cfg(feature = "pico2w")]
        {
            let led = self.led.as_mut().ok_or("CYW43 LED unavailable")?;
            with_timeout(Duration::from_millis(500), led.gpio_set(0, on))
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
                _ => None,
            };
        }
        let pin = slot
            .as_mut()
            .ok_or("GPIO already in use by PWM or I2C; use :reset")?;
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

    async fn register(
        &mut self,
        addr: u8,
        reg: u8,
        data: Option<u8>,
    ) -> Result<Value, &'static str> {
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
        with_timeout(Duration::from_millis(25), async {
            if let Some(byte) = data {
                bus.write_async(addr, [reg, byte]).await?;
                Ok(Value::Unit)
            } else {
                let mut byte = [0];
                bus.write_read_async(addr, [reg], &mut byte).await?;
                Ok(Value::Int(i32::from(byte[0])))
            }
        })
        .await
        .map_err(|_| "I2C timeout; check wiring and pull-ups")?
        .map_err(|e| match e {
            i2c::Error::Abort(i2c::AbortReason::NoAcknowledge) => "I2C device did not acknowledge",
            i2c::Error::Abort(i2c::AbortReason::ArbitrationLoss) => "I2C arbitration lost",
            _ => "I2C transfer failed",
        })
    }

    pub async fn perform(&mut self, action: Action) -> Result<Value, &'static str> {
        match action {
            Action::Print(_) => return Err("output belongs to the console"),
            Action::Sleep(ms) => Timer::after_millis(ms as u64).await,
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
            Action::I2cRead(addr, reg) => return self.register(addr, reg, None).await,
            Action::I2cWrite(addr, reg, data) => return self.register(addr, reg, Some(data)).await,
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
