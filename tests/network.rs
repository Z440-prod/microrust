//! Exercise the VM's station contract entirely in memory.
use microrust::{Action, Event, Network, Value, Vm, network};

#[test]
fn station_credentials_and_ports_are_bounded() {
    for name in ["", "bad\nname", &"é".repeat(17)] {
        assert!(network::credentials(name, "x2345678").is_err());
    }
    for key in ["", "1234567", "1234567\u{7f}", "é2345678", &"x".repeat(64)] {
        let error = network::credentials("unit-test", key).unwrap_err();
        assert!(key.is_empty() || !error.contains(key));
    }
    assert!(network::credentials("a", "        ").is_ok());
    assert!(network::credentials(&"é".repeat(16), &"x".repeat(63)).is_ok());
    for invalid in [i32::MIN, -1, 0, 65536, i32::MAX] {
        assert!(network::port(invalid).is_err());
    }
    assert_eq!(network::port(1), Ok(1));
    assert_eq!(network::port(65535), Ok(65535));
}

#[test]
fn malformed_transfers_never_reach_the_board() {
    for call in [
        "wifi::connect(\"\", \"x2345678\")",
        "wifi::connect(\"test\", \"x\")",
        "wifi::ip(ip)",
        "wifi::ip(short)",
        "net::udp_send(short, 53, ip)",
        "net::udp_send([1, 0, 0, 256], 53, ip)",
        "net::udp_send([0, 0, 0, 0], 53, ip)",
        "net::udp_send([127, 0, 0, 1], 53, ip)",
        "net::udp_send([224, 0, 0, 1], 53, ip)",
        "net::udp_send([255, 255, 255, 255], 53, ip)",
        "net::udp_send(ip, 0, ip)",
        "net::udp_request(ip, 65536, ip, short)",
        "net::udp_request(ip, 53, ip, ip)",
        "net::tcp_request(ip, 53, [256], short)",
        "net::tcp_request(ip, 53, huge, short)",
        "net::udp_request(ip, 53, short, huge)",
    ] {
        let mut vm = Vm::new();
        vm.compile(&format!(
            "let ip=[192,0,2,1]; let mut short=[1]; let mut huge=[0;257]; {call};"
        ))
        .unwrap();
        assert!(vm.run(Value::Unit).is_err(), "{call}");
    }
}

#[test]
fn typed_driver_receives_checked_handles_and_resumes_with_results() {
    use Network::*;
    let mut vm = Vm::new();
    vm.compile(
        r#"
        assert(wifi::available());
        assert(!wifi::connected());
        wifi::connect("unit-test", text::concat("xxxx", "xxxx"));
        let mut host=[0;4];
        wifi::ip(host);
        assert(host[3]==81);
        let peer=[192,0,2,17];
        let tx=[0,255];
        let mut rx=[-1;8];
        assert(net::udp_send(peer, 65535, tx)==2);
        assert(net::udp_request(peer, 1, tx, rx)==3 && rx[2]==49 && rx[7]==0);
        assert(net::tcp_request(peer, 9010, tx, rx)==1 && rx[0]==65 && rx[2]==0);
        wifi::disconnect();
    "#,
    )
    .unwrap();
    let mut reply = Value::Unit;
    for step in 0..8 {
        let Event::Io(Action::Network(op)) = vm.run(reply).unwrap() else {
            panic!("expected station operation {step}");
        };
        reply = match (step, op) {
            (0, Available) => Value::Bool(true),
            (1, Connected) => Value::Bool(false),
            (2, Connect(name, pass)) => {
                assert_eq!(vm.text(name), Some("unit-test"));
                assert_eq!(vm.text(pass), Some("xxxxxxxx"));
                Value::Unit
            }
            (3, Ip(out)) => {
                vm.write_buffer(out, &[192, 0, 2, 81]).unwrap();
                Value::Unit
            }
            (4, UdpSend(ip, 65535, tx)) => {
                assert_eq!(network::address(&vm, ip), Ok([192, 0, 2, 17]));
                let mut bytes = [0; 2];
                assert_eq!(vm.read_buffer(tx, &mut bytes), Ok(2));
                assert_eq!(bytes, [0, 255]);
                Value::Int(2)
            }
            (5, UdpRequest(_, 1, _, rx)) => {
                vm.write_buffer(rx, &[47, 48, 49, 0, 0, 0, 0, 0]).unwrap();
                Value::Int(3)
            }
            (6, TcpRequest(_, 9010, _, rx)) => {
                vm.write_buffer(rx, &[65, 0, 0, 0, 0, 0, 0, 0]).unwrap();
                Value::Int(1)
            }
            (7, Disconnect) => Value::Unit,
            _ => panic!("unexpected station event at {step}"),
        }
    }
    assert_eq!(vm.run(reply), Ok(Event::Done));
}
