# Wi-Fi and telemetry on Pico 2 W

`wifi::available()` reports whether the CYW43 driver initialized. `wifi::connected()` requires both a link and an IPv4 address. Try these two calls at the board prompt. They make no connection. On the desktop, Pico and Pico 2 both return `false`. You can compile the same script for every target.

The Pico 2 W uses the CYW43 for its onboard LED. The station only attempts to join a network when a script calls `wifi::connect`. There is no background search for a network to join and no saved credentials service.

## Send one sample

This function sends a 12-bit ADC reading as two bytes, most significant byte first. Defining it does not transmit anything.

```microrust
fn send_sample(name: str, passphrase: str, collector: Array, port: i32) -> i32 {
    let code = Adc::temp().read();
    let data = [code >> 8, code & 255];
    wifi::connect(name, passphrase);
    let count = net::udp_send(collector, port, data);
    wifi::disconnect();
    count
}
```

Pass your own station name and passphrase, a four-element IPv4 array and the receiving port on a collector you control. To try it locally, use a private, untracked source file and `microrust send` over USB. End the session with `:reset`. Closing the terminal alone leaves the board running.

**Keep credentials out of repositories, examples and bug reports.** Source, console history, diagnostic lines and USB data can expose literals. `save` stores the source in flash, `:show` can display it and old slots can remain recoverable after `:unsave`. A reset clears the session without guaranteeing secure erasure. Never use `save` for a script containing a secret.

## Station API

| Call | Behavior |
| --- | --- |
| `wifi::available() -> bool` | Whether this board initialized its wireless driver |
| `wifi::connected() -> bool` | Whether the station has a link and a DHCP lease |
| `wifi::connect(name, passphrase)` | Join using the [CYW43 driver's WPA2/WPA3 defaults](https://docs.rs/cyw43/0.7.0/cyw43/struct.JoinOptions.html#method.new). Allow up to 15 seconds to join and 15 seconds for DHCP. |
| `wifi::ip(out)` | Write the local IPv4 address into a mutable array of four integers |
| `wifi::disconnect()` | Disable DHCP and leave the network. Safe to repeat on all targets. |

The name must contain 1–32 UTF-8 bytes without control characters. The passphrase must contain 8–63 printable ASCII characters. Open networks are unsupported. Joining again disconnects the previous station first.

An ordinary return leaves the station available to the next REPL line. A device I/O error releases the connection before a [`catch` block](language.md#errors-and-recovery) runs. Catching a local arithmetic error leaves the station unchanged. Check `wifi::connected()` before retrying. An uncaught runtime error, Ctrl-C during execution, a session reset or loading another program also releases the connection. A disconnect timeout reports an error after one second. Power-cycle the board if you see that error.

## Packet API

Pass the peer's IPv4 address as four bytes, for example `[192, 0, 2, 17]`, and a port in 1–65,535. Use a unicast destination. Every payload and reply buffer holds 1–256 integers. Transmit values must be bytes in 0–255. Declare the reply buffer with `let mut`.

| Call | Result |
| --- | --- |
| `net::udp_send(ip, port, data)` | The number of bytes passed to the network stack. UDP delivery is unconfirmed. |
| `net::udp_request(ip, port, data, out)` | Send a datagram and receive one from the specified address and port. Return its length. A reply larger than `out` fails. |
| `net::tcp_request(ip, port, data, out)` | Connect, send the payload, close the write half, then read until EOF or the buffer fills. Return the number of bytes read. A full buffer can contain a prefix of a longer message. |

A successful request fills unused output elements with zero. Errors and interrupts leave the output unchanged, even if the request has already gone out. Each transaction has a five-second deadline and its own socket. The firmware runs one transaction at a time. There is no persistent socket, hostname lookup, TLS or application-level authentication. Use non-sensitive data on a trusted network. Check reply lengths and validate message contents in your application.

## Verification

Run the following commands at the repository root.

```sh
cargo test --locked --test network
cargo test --locked --manifest-path tests/transport/Cargo.toml
```

The first suite checks the VM and its argument validation with a simulated board. The second runs the [firmware transport](../firmware/src/transport.rs) against a second [Embassy stack](https://docs.rs/embassy-net/0.9.1/embassy_net/) over Ethernet queues entirely in RAM. It checks sender filtering, a 256-byte payload, reply size errors, partial TCP reads, output preservation, timeouts, cancellation and reuse. Neither test sends packets on a real network. Radio association, DHCP and live packet delivery remain unverified on hardware.
