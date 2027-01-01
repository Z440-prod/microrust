//! Pico 2 W station. DHCP and the one transaction socket never outlive a session.
use embassy_executor::Spawner;
use embassy_net::{ConfigV4, Ipv4Cidr, Stack, StackResources};
use embassy_time::{Duration, with_timeout};
use microrust::{Network, Value, Vm, network};
use static_cell::StaticCell;

type Result<T> = core::result::Result<T, &'static str>;

#[embassy_executor::task]
async fn driver(mut runner: embassy_net::Runner<'static, cyw43::NetDriver<'static>>) -> ! {
    runner.run().await
}

pub struct Station {
    pub control: cyw43::Control<'static>,
    stack: Stack<'static>,
    active: bool,
}

impl Station {
    pub fn new(
        spawner: Spawner,
        control: cyw43::Control<'static>,
        device: cyw43::NetDriver<'static>,
    ) -> Self {
        static RESOURCES: StaticCell<StackResources<2>> = StaticCell::new();
        let (stack, runner) = embassy_net::new(
            device,
            Default::default(),
            RESOURCES.init(StackResources::new()),
            embassy_rp::clocks::RoscRng.next_u64(),
        );
        spawner.spawn(driver(runner).unwrap());
        Self {
            control,
            stack,
            active: false,
        }
    }

    pub async fn disconnect(&mut self) -> Result<()> {
        if self.active {
            self.stack.set_config_v4(ConfigV4::None);
            with_timeout(Duration::from_secs(1), async {
                self.control.leave().await;
                self.stack.wait_link_down().await;
            })
            .await
            .map_err(|_| "Wi-Fi disconnect timed out; reset the board")?;
            self.active = false;
        }
        Ok(())
    }

    async fn connect(&mut self, name: &str, password: &str) -> Result<()> {
        network::credentials(name, password)?;
        self.disconnect().await?;
        // Mark before the first await so an interrupted join also gets disassociated.
        self.active = true;
        self.stack.set_config_v4(ConfigV4::Dhcp(Default::default()));
        with_timeout(
            Duration::from_secs(15),
            self.control
                .join(name, cyw43::JoinOptions::new(password.as_bytes())),
        )
        .await
        .map_err(|_| "Wi-Fi join timed out")?
        .map_err(|_| "Wi-Fi join failed")?;
        with_timeout(Duration::from_secs(15), self.stack.wait_config_up())
            .await
            .map_err(|_| "DHCP timed out")?;
        Ok(())
    }

    fn local(&self) -> Result<Ipv4Cidr> {
        self.stack
            .config_v4()
            .filter(|_| self.active && self.stack.is_link_up())
            .map(|config| config.address)
            .ok_or("Wi-Fi is not connected")
    }

    pub async fn perform(&mut self, op: Network, vm: &mut Vm) -> Result<Value> {
        use Network::*;
        match op {
            Available => return Ok(Value::Bool(true)),
            Connected => return Ok(Value::Bool(self.local().is_ok())),
            Connect(name, pass) => {
                let name = vm.text(name).ok_or("invalid Wi-Fi name")?;
                let pass = vm.text(pass).ok_or("invalid Wi-Fi passphrase")?;
                self.connect(name, pass).await?;
            }
            Disconnect => self.disconnect().await?,
            Ip(out) => vm.write_buffer(out, &self.local()?.address().octets())?,
            UdpSend(..) | UdpRequest(..) | TcpRequest(..) => {
                return crate::transport::exchange(self.stack, self.local()?, op, vm).await;
            }
        }
        Ok(Value::Unit)
    }
}
