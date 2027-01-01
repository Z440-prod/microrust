//! Two Embassy Ethernet stacks connected by memory queues. No OS or radio sockets.
#[path = "../../firmware/src/transport.rs"]
mod transport;

use embassy_futures::join::join;
use embassy_net::{
    Config, Ipv4Address, Ipv4Cidr, Runner, Stack, StackResources, StaticConfigV4,
    driver::{HardwareAddress, LinkState},
    tcp::TcpSocket,
    udp::{PacketMetadata, UdpSocket},
};
use embassy_net_driver_channel as channel;
use embassy_time::{Duration, MockDriver, with_timeout};
use microrust::{Action, Event, Network, Value, Vm};
use std::pin::pin;
use std::task::{Context, Waker};

const MTU: usize = 1514;
type Wire<'a> = channel::Runner<'a, MTU>;

fn node<'a>(
    id: u8,
    state: &'a mut channel::State<MTU, 2, 2>,
    res: &'a mut StackResources<2>,
) -> (Wire<'a>, Stack<'a>, Runner<'a, channel::Device<'a, MTU>>) {
    let (mut wire, device) = channel::new(state, HardwareAddress::Ethernet([2, 0, 0, 0, 0, id]));
    wire.set_link_state(LinkState::Up);
    let cfg = Config::ipv4_static(StaticConfigV4 {
        address: Ipv4Cidr::new(Ipv4Address::new(192, 0, 2, id), 24),
        gateway: None,
        dns_servers: Default::default(),
    });
    let (stack, runner) = embassy_net::new(device, cfg, res, id.into());
    (wire, stack, runner)
}

fn pump(from: &mut Wire<'_>, to: &mut Wire<'_>) {
    while let (Some(tx), Some(rx)) = (from.try_tx_buf(), to.try_rx_buf()) {
        rx[..tx.len()].copy_from_slice(tx);
        to.rx_done(tx.len());
        from.tx_done();
    }
}

fn action(vm: &mut Vm, call: &str) -> Network {
    vm.compile(call).unwrap();
    let Event::Io(Action::Network(net)) = vm.run(Value::Unit).unwrap() else {
        panic!("no transaction emitted");
    };
    net
}

async fn udp_peer(peer: Stack<'_>, answer: Option<&[u8]>) {
    let (mut rx, mut tx) = ([0; 256], [0; 256]);
    let (mut rm, mut tm) = ([PacketMetadata::EMPTY], [PacketMetadata::EMPTY]);
    let mut socket = UdpSocket::new(peer, &mut rm, &mut rx, &mut tm, &mut tx);
    socket.bind(9000).unwrap();
    let mut buf = [0; 256];
    let (len, remote) = socket.recv_from(&mut buf).await.unwrap();
    assert_eq!(&buf[..len], &[255; 256]);
    if let Some(data) = answer {
        let (mut tx, mut tm) = ([0; 16], [PacketMetadata::EMPTY]);
        let mut wrong = UdpSocket::new(peer, &mut [], &mut [], &mut tm, &mut tx);
        wrong.bind(9001).unwrap();
        wrong
            .send_to(b"wrong sender", remote.endpoint)
            .await
            .unwrap();
        wrong.flush().await;
        socket.send_to(data, remote.endpoint).await.unwrap();
        socket.flush().await;
    }
}

async fn tcp_peer(peer: Stack<'_>) {
    let (mut rx, mut tx) = ([0; 512], [0; 256]);
    let mut socket = TcpSocket::new(peer, &mut rx, &mut tx);
    socket.accept(9000).await.unwrap();
    let mut bytes = [0; 300];
    let mut used = 0;
    loop {
        let n = socket.read(&mut bytes[used..]).await.unwrap();
        if n == 0 {
            break;
        }
        used += n;
    }
    assert_eq!(&bytes[..used], &[255; 256]);
    for part in [b"ab", b"cd"] {
        assert_eq!(socket.write(part).await.unwrap(), 2);
        socket.flush().await.unwrap();
    }
    socket.close();
    socket.flush().await.unwrap();
}

async fn exchange(client: Stack<'_>, vm: &mut Vm, call: &str) -> Result<Value, &'static str> {
    let op = action(vm, call);
    transport::exchange(client, client.config_v4().unwrap().address, op, vm).await
}

async fn exercise(client: Stack<'_>, peer: Stack<'_>) {
    let mut vm = Vm::new();
    vm.compile("let ip=[192,0,2,2]; let tx=[255;256]; let mut rx=[11;8];")
        .unwrap();
    assert_eq!(vm.run(Value::Unit), Ok(Event::Done));
    assert_eq!(
        exchange(client, &mut vm, "net::udp_send([192,0,2,255],9000,tx);").await,
        Err("expected a unicast IPv4 address")
    );
    let query = "net::udp_request(ip,9000,tx,rx);";
    // Repeated cancellations and timeouts must free the socket and preserve the destination.
    for _ in 0..3 {
        let ((), outcome) = join(
            udp_peer(peer, None),
            with_timeout(Duration::from_millis(100), exchange(client, &mut vm, query)),
        )
        .await;
        assert!(outcome.is_err());
    }
    let ((), timeout) = join(udp_peer(peer, None), exchange(client, &mut vm, query)).await;
    assert_eq!(timeout, Err("network transaction timed out"));
    let ((), large) = join(
        udp_peer(peer, Some(b"too large")),
        exchange(client, &mut vm, query),
    )
    .await;
    assert_eq!(large, Err("UDP reply exceeds output buffer"));
    vm.compile("assert(rx.sum()==88);").unwrap();
    assert_eq!(vm.run(Value::Unit), Ok(Event::Done));
    let ((), sent) = join(
        udp_peer(peer, None),
        exchange(client, &mut vm, "assert(net::udp_send(ip,9000,tx)==256);"),
    )
    .await;
    assert_eq!(vm.run(sent.unwrap()), Ok(Event::Done));
    let check_udp = "assert(net::udp_request(ip,9000,tx,rx)==2);
        assert(rx[0]==79 && rx[1]==75 && rx.sum()==154);";
    let ((), answer) = join(
        udp_peer(peer, Some(b"OK")),
        exchange(client, &mut vm, check_udp),
    )
    .await;
    assert_eq!(vm.run(answer.unwrap()), Ok(Event::Done));
    let unconnected = "net::tcp_request([192,0,2,3],9000,tx,rx);";
    let canceled = with_timeout(
        Duration::from_millis(100),
        exchange(client, &mut vm, unconnected),
    )
    .await;
    assert!(canceled.is_err());
    assert_eq!(
        exchange(client, &mut vm, unconnected).await,
        Err("network transaction timed out")
    );
    vm.compile("assert(rx.sum()==154);").unwrap();
    assert_eq!(vm.run(Value::Unit), Ok(Event::Done));
    let check_tcp = "assert(net::tcp_request(ip,9000,tx,rx)==4);
        assert(rx[0]==97 && rx[3]==100 && rx.sum()==394);";
    let ((), answer) = join(tcp_peer(peer), exchange(client, &mut vm, check_tcp)).await;
    assert_eq!(vm.run(answer.unwrap()), Ok(Event::Done));
    let check_full = "assert(net::tcp_request(ip,9000,tx,rx[..4])==4);
        assert(rx[0]==97 && rx[3]==100);";
    let ((), answer) = join(tcp_peer(peer), exchange(client, &mut vm, check_full)).await;
    assert_eq!(vm.run(answer.unwrap()), Ok(Event::Done));
}

#[test]
fn packets_timeouts_cancellation_and_recovery() {
    let clock = MockDriver::get();
    clock.reset();
    let (mut s, mut t) = (channel::State::new(), channel::State::new());
    let (mut left, mut right) = (StackResources::new(), StackResources::new());
    let (mut a, client, mut runner_a) = node(1, &mut s, &mut left);
    let (mut b, peer, mut runner_b) = node(2, &mut t, &mut right);
    let (mut x, mut y) = (pin!(runner_a.run()), pin!(runner_b.run()));
    let mut scenario = pin!(exercise(client, peer));
    let mut cx = Context::from_waker(Waker::noop());
    for _ in 0..15000 {
        if scenario.as_mut().poll(&mut cx).is_ready() {
            return;
        }
        assert!(x.as_mut().poll(&mut cx).is_pending());
        assert!(y.as_mut().poll(&mut cx).is_pending());
        pump(&mut a, &mut b);
        pump(&mut b, &mut a);
        clock.advance(Duration::from_millis(1));
    }
    panic!("transaction did not finish in 15 simulated seconds");
}
