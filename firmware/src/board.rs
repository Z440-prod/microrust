use embassy_rp::{
    adc::{Adc, Blocking, Channel},
    gpio::{Flex, Level, Pull},
};
use embassy_time::{Instant, Timer};
use microrust::{Action, LED, Mode, TEMPERATURE, Value};

pub struct Board {
    #[cfg(feature = "pico2w")]
    pub led: Option<cyw43::Control<'static>>,
    #[cfg(not(feature = "pico2w"))]
    pub led: embassy_rp::gpio::Output<'static>,
    pub led_on: bool,
    pub digital: [Flex<'static>; 23],
    pub modes: [Option<Mode>; 23],
    pub adc: Adc<'static, Blocking>,
    pub channels: [Channel<'static>; 4],
}

impl Board {
    pub fn release(&mut self) {
        for (pin, mode) in self.digital.iter_mut().zip(self.modes.iter_mut()) {
            if mode.take().is_some() {
                pin.set_as_input();
                pin.set_pull(Pull::None);
            }
        }
    }

    async fn led_write(&mut self, on: bool) -> Result<(), &'static str> {
        #[cfg(not(feature = "pico2w"))]
        self.led.set_level(Level::from(on));
        #[cfg(feature = "pico2w")]
        {
            use embassy_time::{Duration, with_timeout};
            let led = self.led.as_mut().ok_or("CYW43 LED unavailable")?;
            with_timeout(Duration::from_millis(500), led.gpio_set(0, on))
                .await
                .map_err(|_| "CYW43 LED timed out")?;
        }
        self.led_on = on;
        Ok(())
    }

    pub async fn perform(&mut self, action: Action) -> Result<Value, &'static str> {
        match action {
            Action::Print(_) => return Err("output belongs to the console"),
            Action::Sleep(ms) => Timer::after_millis(ms as u64).await,
            Action::Millis => return Ok(Value::Int(Instant::now().as_millis() as i32)),
            Action::Micros => return Ok(Value::Int(Instant::now().as_micros() as i32)),
            Action::Configure(id, mode) => {
                if mode != Mode::Analog {
                    let pin = self.digital.get_mut(id as usize).ok_or("invalid GPIO")?;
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
                }
                return Ok(Value::Pin(id, mode));
            }
            Action::Read(LED, _) => return Ok(Value::Bool(self.led_on)),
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
                let pin = self.digital.get(id as usize).ok_or("invalid GPIO")?;
                if self.modes[id as usize] != Some(mode) {
                    return Err("pin mode changed");
                }
                return Ok(Value::Bool(if mode == Mode::Output {
                    pin.is_set_high()
                } else {
                    pin.is_high()
                }));
            }
            Action::Write(LED, state) => self.led_write(state.unwrap_or(!self.led_on)).await?,
            Action::Write(id, state) => {
                let pin = self.digital.get_mut(id as usize).ok_or("invalid GPIO")?;
                if self.modes[id as usize] != Some(Mode::Output) {
                    return Err("pin mode changed");
                }
                pin.set_level(Level::from(state.unwrap_or(!pin.is_set_high())));
            }
        }
        Ok(Value::Unit)
    }
}
