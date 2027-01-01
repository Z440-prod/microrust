//! Checked, explicit station operations. The VM passes buffer handles to the board.
use crate::{Value, Vm};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Network {
    Available,
    Connected,
    Connect(Value, Value),
    Disconnect,
    Ip(Value),
    UdpSend(Value, u16, Value),
    UdpRequest(Value, u16, Value, Value),
    TcpRequest(Value, u16, Value, Value),
}

pub fn credentials(ssid: &str, password: &str) -> Result<(), &'static str> {
    if !(1..=32).contains(&ssid.len()) || ssid.chars().any(char::is_control) {
        return Err("expected a Wi-Fi name of 1..32 UTF-8 bytes without control characters");
    }
    if !(8..=63).contains(&password.len()) || !password.bytes().all(|b| (32..=126).contains(&b)) {
        return Err("expected a Wi-Fi passphrase of 8..63 printable ASCII characters");
    }
    Ok(())
}

pub fn address(vm: &Vm, ip: Value) -> Result<[u8; 4], &'static str> {
    let mut octets = [0; 4];
    if vm.buffer_len(ip)? != octets.len() {
        return Err("IPv4 address needs four bytes");
    }
    vm.read_buffer(ip, &mut octets)?;
    if matches!(octets[0], 0 | 127 | 224..=255) {
        return Err("expected a unicast IPv4 address");
    }
    Ok(octets)
}

pub fn port(n: i32) -> Result<u16, &'static str> {
    if !(1..=65535).contains(&n) {
        return Err("port must be 1..65535");
    }
    Ok(n as u16)
}
