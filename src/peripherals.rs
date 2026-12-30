//! Shared limits for scripts, desktop simulation and the Pico drivers.

pub const MAX_TRANSFER: usize = 256;

pub fn spi_hz(n: i32) -> Result<u32, &'static str> {
    match n {
        10_000..=8_000_000 => Ok(n as u32),
        _ => Err("SPI frequency must be 10000..8000000 Hz"),
    }
}

pub fn uart_baud(n: i32) -> Result<u32, &'static str> {
    match n {
        1_200..=1_000_000 => Ok(n as u32),
        _ => Err("UART baud must be 1200..1000000"),
    }
}

pub fn pwm_hz(n: i32) -> Result<u32, &'static str> {
    match n {
        10..=100_000 => Ok(n as u32),
        _ => Err("PWM frequency must be 10..100000 Hz"),
    }
}

pub fn duty(n: i32) -> Result<u16, &'static str> {
    match n {
        0..=1000 => Ok(n as u16),
        _ => Err("duty must be 0..1000 per mille"),
    }
}

pub fn address(n: i32) -> Result<u8, &'static str> {
    match n {
        0x08..=0x77 => Ok(n as u8),
        _ => Err("I2C address must be 0x08..0x77"),
    }
}

pub fn byte(n: i32) -> Result<u8, &'static str> {
    u8::try_from(n).map_err(|_| "expected a byte in 0..255")
}

/// Return (divider, TOP). Keep TOP + 1 representable for a full-on output.
pub fn pwm_timing(clock: u32, hz: u32) -> Result<(u8, u16), &'static str> {
    pwm_hz(hz as i32)?;
    let divider = clock.div_ceil(hz).div_ceil(u16::MAX as u32);
    if !(1..=255).contains(&divider) || clock < hz {
        return Err("PWM frequency unavailable at this clock");
    }
    let period = hz * divider;
    let ticks = clock / period + u32::from((clock % period) * 2 >= period);
    Ok((divider as u8, (ticks - 1) as u16))
}

/// Round the requested duty to the nearest counter tick.
pub fn pwm_compare(top: u16, permille: u16) -> Result<u16, &'static str> {
    duty(i32::from(permille))?;
    let ticks = (u32::from(top) + 1) * u32::from(permille);
    u16::try_from((ticks + 500) / 1000).map_err(|_| "PWM compare out of range")
}
