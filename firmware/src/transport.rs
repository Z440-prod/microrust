//! Bounded request/response transport shared with the in-memory Ethernet tests.
use embassy_net::{
    IpEndpoint, Ipv4Address, Ipv4Cidr, Stack,
    tcp::TcpSocket,
    udp::{PacketMetadata, UdpSocket},
};
use embassy_time::{Duration, with_timeout};
use microrust::{Network, Value, Vm, network, peripherals::MAX_TRANSFER};

type Result<T> = core::result::Result<T, &'static str>;

pub async fn exchange(
    stack: Stack<'_>,
    local: Ipv4Cidr,
    op: Network,
    vm: &mut Vm,
) -> Result<Value> {
    use Network::*;
    let (ip, port, tx, out) = match op {
        UdpSend(ip, port, tx) => (ip, port, tx, None),
        UdpRequest(ip, port, tx, out) | TcpRequest(ip, port, tx, out) => (ip, port, tx, Some(out)),
        _ => return Err("expected a network transaction"),
    };
    let dest = Ipv4Address::from(network::address(vm, ip)?);
    if local.broadcast() == Some(dest) {
        return Err("expected a unicast IPv4 address");
    }
    let endpoint = IpEndpoint::new(dest.into(), port);
    let mut payload = [0; MAX_TRANSFER];
    let sent = vm.read_buffer(tx, &mut payload)?;
    let payload = &payload[..sent];
    let mut reply = [0; MAX_TRANSFER];
    let len = out.map_or(Ok(0), |value| vm.buffer_len(value))?;
    let n = with_timeout(Duration::from_secs(5), async {
        if matches!(op, TcpRequest(..)) {
            tcp(stack, endpoint, payload, &mut reply[..len]).await
        } else {
            udp(stack, endpoint, payload, &mut reply[..len]).await
        }
    })
    .await
    .map_err(|_| "network transaction timed out")??;
    if let Some(out) = out {
        vm.write_buffer(out, &reply[..len])?;
    }
    Ok(Value::Int(n as i32))
}

async fn udp(
    stack: Stack<'_>,
    peer: IpEndpoint,
    payload: &[u8],
    reply: &mut [u8],
) -> Result<usize> {
    let (mut rx, mut tx) = ([0; 1472], [0; MAX_TRANSFER]);
    let (mut rxm, mut txm) = ([PacketMetadata::EMPTY], [PacketMetadata::EMPTY]);
    let mut socket = UdpSocket::new(stack, &mut rxm, &mut rx, &mut txm, &mut tx);
    socket.bind(0).map_err(|_| "UDP bind failed")?;
    socket
        .send_to(payload, peer)
        .await
        .map_err(|_| "UDP send failed")?;
    socket.flush().await;
    if reply.is_empty() {
        return Ok(payload.len());
    }
    loop {
        if let Some(result) = socket
            .recv_from_with(|bytes, meta| {
                (meta.endpoint == peer).then(|| {
                    reply
                        .get_mut(..bytes.len())
                        .ok_or("UDP reply exceeds output buffer")?
                        .copy_from_slice(bytes);
                    Ok(bytes.len())
                })
            })
            .await
        {
            return result;
        }
    }
}

async fn tcp(
    stack: Stack<'_>,
    peer: IpEndpoint,
    mut payload: &[u8],
    reply: &mut [u8],
) -> Result<usize> {
    let (mut rx, mut tx) = ([0; MAX_TRANSFER], [0; MAX_TRANSFER]);
    let mut socket = TcpSocket::new(stack, &mut rx, &mut tx);
    socket
        .connect(peer)
        .await
        .map_err(|_| "TCP connect failed")?;
    while !payload.is_empty() {
        let n = socket.write(payload).await.map_err(|_| "TCP send failed")?;
        if n == 0 {
            return Err("TCP closed during send");
        }
        payload = &payload[n..];
    }
    socket.close();
    socket.flush().await.map_err(|_| "TCP flush failed")?;
    let mut used = 0;
    while used < reply.len() {
        let n = socket
            .read(&mut reply[used..])
            .await
            .map_err(|_| "TCP receive failed")?;
        if n == 0 {
            break;
        }
        used += n;
    }
    Ok(used)
}
