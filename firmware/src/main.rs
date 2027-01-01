#![no_std]
#![no_main]

mod board;
mod console;
#[cfg(feature = "pico2w")]
mod network;
#[cfg(feature = "pico2w")]
mod transport;

use board::{Board, Hardware};
use embassy_executor::Spawner;
use embassy_rp::{
    adc::{Adc, Channel},
    binary_info as bi, bind_interrupts,
    flash::Flash,
    gpio::{Level, Output, Pull},
    peripherals::USB,
    usb::{Driver, InterruptHandler},
};
use embassy_usb::class::cdc_acm::{CdcAcmClass, State};
use static_cell::{ConstStaticCell, StaticCell};

#[cfg(feature = "pico")]
const BOARD: &str = "Pico";
#[cfg(feature = "pico2")]
const BOARD: &str = "Pico 2";
#[cfg(feature = "pico2w")]
const BOARD: &str = "Pico 2 W";

#[unsafe(link_section = ".bi_entries")]
#[used]
static INFO: [bi::EntryAddr; 4] = [
    bi::rp_program_name!(c"microRust"),
    bi::rp_cargo_version!(),
    bi::rp_program_url!(c"https://github.com/Z440-prod/microrust"),
    #[cfg(feature = "pico")]
    bi::rp_program_description!(c"USB scripting for Raspberry Pi Pico"),
    #[cfg(feature = "pico2")]
    bi::rp_program_description!(c"USB scripting for Raspberry Pi Pico 2"),
    #[cfg(feature = "pico2w")]
    bi::rp_program_description!(c"USB scripting for Raspberry Pi Pico 2 W"),
];

bind_interrupts!(struct UsbIrq {
    USBCTRL_IRQ => InterruptHandler<USB>;
});

type Usb = Driver<'static, USB>;

#[embassy_executor::task]
async fn usb_task(mut usb: embassy_usb::UsbDevice<'static, Usb>) -> ! {
    usb.run().await
}

#[cfg(feature = "pico2w")]
mod wireless {
    use super::*;
    use cyw43_pio::{PioSpi, RM2_CLOCK_DIVIDER};
    use embassy_rp::{Peri, dma, peripherals::*, pio};
    use embassy_time::{Duration, with_timeout};

    bind_interrupts!(struct Irqs {
        PIO0_IRQ_0 => pio::InterruptHandler<PIO0>;
        DMA_IRQ_0 => dma::InterruptHandler<DMA_CH0>;
    });

    type Spi = cyw43::SpiBus<Output<'static>, PioSpi<'static, PIO0, 0>>;

    #[embassy_executor::task]
    async fn driver(runner: cyw43::Runner<'static, Spi>) -> ! {
        runner.run().await
    }

    pub async fn init(
        spawner: Spawner,
        pio: Peri<'static, PIO0>,
        dma: Peri<'static, DMA_CH0>,
        enable: Peri<'static, PIN_23>,
        data: Peri<'static, PIN_24>,
        select: Peri<'static, PIN_25>,
        clock: Peri<'static, PIN_29>,
    ) -> Option<network::Station> {
        let mut pio = pio::Pio::new(pio, Irqs);
        let power = Output::new(enable, Level::Low);
        let cs = Output::new(select, Level::High);
        let spi = PioSpi::new(
            &mut pio.common,
            pio.sm0,
            RM2_CLOCK_DIVIDER,
            pio.irq0,
            cs,
            data,
            clock,
            dma::Channel::new(dma, Irqs),
        );
        static STATE: StaticCell<cyw43::State> = StaticCell::new();
        with_timeout(Duration::from_secs(5), async {
            let (device, mut control, runner) = cyw43::new(
                STATE.init(cyw43::State::new()),
                power,
                spi,
                &cyw43_setup::FW,
                &cyw43_setup::NVRAM,
            )
            .await;
            spawner.spawn(driver(runner).unwrap());
            control.init(cyw43_setup::CLM).await;
            control.gpio_set(0, false).await;
            network::Station::new(spawner, control, device)
        })
        .await
        .ok()
    }
}

#[embassy_executor::main]
async fn main(spawner: Spawner) -> ! {
    let p = embassy_rp::init(Default::default());
    // Development VID/PID used by Embassy's USB examples.
    let mut config = embassy_usb::Config::new(0xc0de, 0xcafe);
    config.manufacturer = Some("microRust");
    config.product = Some("microRust USB console");
    config.serial_number = None;
    config.max_packet_size_0 = 64;
    static DESCRIPTOR: ConstStaticCell<[u8; 256]> = ConstStaticCell::new([0; 256]);
    static BOS: ConstStaticCell<[u8; 256]> = ConstStaticCell::new([0; 256]);
    static CONTROL: ConstStaticCell<[u8; 64]> = ConstStaticCell::new([0; 64]);
    static CDC: StaticCell<State> = StaticCell::new();
    let mut builder = embassy_usb::Builder::new(
        Driver::new(p.USB, UsbIrq),
        config,
        DESCRIPTOR.take(),
        BOS.take(),
        &mut [],
        CONTROL.take(),
    );
    let serial = CdcAcmClass::new(&mut builder, CDC.init(State::new()), 64);
    spawner.spawn(usb_task(builder.build()).unwrap());

    #[cfg(not(feature = "pico2w"))]
    let led = Output::new(p.PIN_25, Level::Low);
    #[cfg(feature = "pico2w")]
    let led = wireless::init(
        spawner, p.PIO0, p.DMA_CH0, p.PIN_23, p.PIN_24, p.PIN_25, p.PIN_29,
    )
    .await;

    let mut board = Hardware {
        led,
        led_on: false,
        gp0: p.PIN_0,
        gp4: p.PIN_4,
        gp5: p.PIN_5,
        gp12: p.PIN_12,
        gp13: p.PIN_13,
        gp16: p.PIN_16,
        gp18: p.PIN_18,
        gp19: p.PIN_19,
        spi: p.SPI0,
        uart: p.UART0,
        slice: p.PWM_SLICE0,
        i2c: p.I2C0,
        digital: [
            None,
            Some(p.PIN_1.into()),
            Some(p.PIN_2.into()),
            Some(p.PIN_3.into()),
            None,
            None,
            Some(p.PIN_6.into()),
            Some(p.PIN_7.into()),
            Some(p.PIN_8.into()),
            Some(p.PIN_9.into()),
            Some(p.PIN_10.into()),
            Some(p.PIN_11.into()),
            None,
            None,
            Some(p.PIN_14.into()),
            Some(p.PIN_15.into()),
            None,
            Some(p.PIN_17.into()),
            None,
            None,
            Some(p.PIN_20.into()),
            Some(p.PIN_21.into()),
            Some(p.PIN_22.into()),
        ],
        adc: Adc::new_blocking(p.ADC, Default::default()),
        channels: [
            Channel::new_pin(p.PIN_26, Pull::None),
            Channel::new_pin(p.PIN_27, Pull::None),
            Channel::new_pin(p.PIN_28, Pull::None),
            Channel::new_temp_sensor(p.ADC_TEMP_SENSOR),
        ],
    };
    let mut flash = Flash::new_blocking(p.FLASH);
    console::serve(serial, &mut board, &mut flash).await
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    // A fatal driver fault must not repeatedly restart an unsafe startup script.
    embassy_rp::rom_data::reset_to_usb_boot(0, 0);
    loop {
        cortex_m::asm::wfe();
    }
}
