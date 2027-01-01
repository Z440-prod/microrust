# Standard library

Use `name::function(arguments)` in a file or at the prompt. No import is needed for these **129 functions in 16 namespaces**. Run `microrust libs` to browse the catalog and `microrust libs json` for exact types. [Bundled source modules](packages.md) use `mod name;` instead. See [types and limits](language.md) before porting code.

## Make a message

Run `microrust run examples/telemetry.mr` to pack four readings, send the bytes through Base64 and JSON, then verify the checksum and decode the samples. The [full example](../examples/telemetry.mr) runs on the desktop and Pico. Here is a shorter version.

```rust
let readings = [2000, 2040, 2056, 2096];
let mut packet = [0; 8];
struct::pack_into("<4H", packet, 0, readings);
let msg = json::add_str("{}", "packet", base64::encode(packet));
print(json::add_i32(msg, "crc16", binascii::crc16(packet)));
```

Expected output is `{"packet":"0Af4BwgIMAg=","crc16":19786}`. Use a mutable destination for decode or pack operations. An array of bytes is an `Array` of integers in 0–255. Each element uses one 32-bit word. Local and global arrays share a pool of 1,024 integers. Decode large payloads in chunks so the output fits the text pool.

## Signals and networking

| Namespace | Available operations | How to use it |
| --- | --- | --- |
| `signal` | `fir`, `low_pass`, `peak`, `crossed` | [Filter integer samples](native.md#try-the-included-signal-processor) on any target. |
| `wifi` | `available`, `connected`, `connect`, `ip`, `disconnect` | [Check the station state](network.md#station-api) or join a network on Pico 2 W. |
| `net` | `udp_send`, `udp_request`, `tcp_request` | [Exchange a bounded IPv4 packet](network.md#packet-api) on Pico 2 W. |

## Numbers and samples

```rust
let mut readings = [15, 20, 7, 18, 800];
let middle = statistics::median(readings);
array::sort(readings);
let below = bisect::bisect_left(readings, 18);
assert(below == 2);
print(middle);
```

The median is 18. The two values below it are 7 and 15. Use `statistics::median` before sorting if you need to preserve the original order.

| Namespace | Operations and conventions |
| --- | --- |
| `math` | `pi()`, `tau()`, `e()`, `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2(y, x)`, `sinh`, `cosh`, `tanh`, `degrees`, `radians`. Trigonometry uses radians. |
| `math` | `sqrt`, `cbrt`, `hypot(x, y)`, `pow(x, y)`, `exp`, `expm1`, `log` (natural), `log2`, `log10`, `log1p`, `fabs`, `copysign(x, y)`, `fmod(x, y)`, `floor`, `ceil`, `round` and `trunc`. Arguments and results are `f32`. Round ties away from zero. Nonfinite results raise errors. |
| `statistics` | `mean`, `median`, population `pvariance` and `pstdev`, sample `variance` and `stdev`. Each accepts an integer array and returns `f32`. Sample calculations require two or more elements. No input is changed. |
| `array` | `min(a)`, `max(a)`, `find(a, n)` (−1 if absent), `count(a, n)`, `equals(a, b)` for contents. `copy(dst, src)` needs equal lengths. `fill(a, n)`, `reverse(a)`, `rotate_left(a, n)` and `sort(a)` mutate the first argument. A negative rotation goes right. |
| `bisect` | `bisect_left(a, n)` and `bisect_right(a, n)` return insertion positions before and after equal values in a sorted ascending array. The caller must ensure the order. |
| `bits` | `count_ones`, `leading_zeros`, `trailing_zeros`, `reverse`, `swap_bytes`, `rotate_left(n, k)` and `rotate_right(n, k)` on 32 bits. `shr(n, k)` shifts in zeros for `k` in 0–31. `signed(n, width)` sign-extends 1–32 low bits. |
| `random` | `seed(n)`, `random()` in [0, 1), `randrange(stop)` with an exclusive positive stop, `randint(lo, hi)` with inclusive endpoints, `choice(a)` and in-place `shuffle(a)`. The 32-bit generator starts at seed zero on reset. Use this repeatable sequence for simulation only. |

## Text and JSON

```rust
let name = text::trim("  café  ");
assert(text::chars(name) == 4 && name.len() == 5);
let msg = json::add_str("{}", "sensor", name);
let result = json::add_bool(msg, "ready", true);
if json::get_bool(result, "ready") {
    print(json::get_str(result, "sensor"));
}
```

- **`text`** supports `concat`, `trim`, ASCII `upper` and `lower`, `starts_with`, `ends_with`, `find` (byte index or −1), `byte_at`, `slice(s, start, end)` and `chars`. Slice offsets are bytes, end exclusive, and both must be UTF-8 boundaries. `ord` needs one Unicode scalar. `chr` takes its integer code point.
- Use `text::parse_int` for decimal `i32` and `text::parse_float` for `f32`. Both trim surrounding whitespace. Convert back with `from_int`, `from_float` or `from_bool`. `encode(s, dst)` writes UTF-8 and returns the byte count. `decode(src, count)` checks that prefix before returning text.
- **`json`** provides `is_object(s)`, `has(obj, key)`, `get_i32`, `get_f32`, `get_bool` and `get_str`. Read fields of the outer object by name. Missing, repeated or wrongly typed requested fields raise errors on a typed read. `add_i32`, `add_f32`, `add_bool` and `add_str` take an object string, a new key and a value. They return a new string and reject an existing key. Start with `"{}"`. `quote(s)` escapes a string with its surrounding quotes.
- `json::array(a)` produces a JSON integer array. `json::parse_array(s, dst)` writes integer elements and returns the count, preserving any unused tail. Malformed input and capacity errors leave the destination unchanged. The parser has an eight-entry nesting stack. There is no general object or dictionary type.
- Newly built text is limited to 1,024 UTF-8 bytes per result and shares a 4,096-byte pool with literals. Control characters other than tab, newline and carriage return are rejected. Keep arbitrary binary data in arrays. `:mem` displays pool use. `:reset` discards the session.

## Binary formats

```rust
let values = [-10, 1234];
let mut packet = [0; 5];
let mut result = [0; 2];
assert(struct::calcsize(">hxH") == 5);
struct::pack_into(">hxH", packet, 0, values);
print(binascii::hexlify(packet));
struct::unpack_from(">hxH", packet, 0, result);
assert(array::equals(values, result));
```

This prints `fff60004d2`. Use `<` for little endian or `>` and `!` for big endian. Follow with `b/B`, `h/H` or `i/I` for signed/unsigned 8-, 16- or 32-bit fields, and `x` for one padding byte. Prefix a field with a positive repeat count such as `4H`. No alignment is added. Both 32-bit formats preserve the raw bits in a signed `i32`. Use `struct::float_bits(x)` and `struct::from_bits(n)` for finite `f32` bit patterns.

- `struct::pack_into(format, bytes, offset, values)` and `struct::unpack_from(format, bytes, offset, values)` return the byte size. The offset is measured in bytes. Use exactly one value per nonpadding field. Errors leave the destination unchanged.
- `base64::encode(a)` and `base64::decode(s, dst)` use standard padded Base64. `binascii::hexlify(a)` emits lowercase hex. `binascii::unhexlify(s, dst)` accepts pairs of upper- or lowercase digits. Both decoders return a byte count and preserve the unused tail.
- `binascii::crc16(a)` uses CRC-16/CCITT-FALSE with initial value `0xffff`. `binascii::crc32(a)` returns the CRC-32/ISO-HDLC bit pattern as a signed integer. Use the complete byte array. Checksums detect accidental corruption.

## Time and machine

`time::ticks_ms()` and `time::ticks_us()` read signed 32-bit wrapping counters. Use `time::ticks_add(start, delta)` and `time::ticks_diff(now, then)` with intervals shorter than half the counter range. `time::sleep_ms(n)` and `time::sleep_us(n)` take nonnegative delays. Scheduling and USB service can add latency.

`machine::freq()` returns the Pico system clock in Hz and requires a board. `machine::adc_uv(raw, reference_uv)` scales a 12-bit sample by a positive reference in microvolts, dividing by 4,096. `machine::temp_c(raw)` estimates RP-series die temperature in °C with the nominal 3.3 V reference. See the [chip report example](../examples/report.mr), [sensor limitations](peripherals.md#analog-input) and [bus connections](buses.md).
