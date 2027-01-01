//! Adapters for ordinary no_std Rust functions. All borrows end with the call.

macro_rules! span {
    ($vm:ident, $v:ident, Array) => {
        $vm.array_range($v, false)?
    };
    ($vm:ident, $v:ident, ArrayMut) => {
        $vm.array_range($v, true)?
    };
    ($vm:ident, $v:ident, $other:ident) => {
        0..0
    };
}

// A read-only operation can borrow the same array multiple times. With any
// writable parameter require disjoint spans before giving the port access.
macro_rules! borrow_buffers {
    ($data:expr, $ranges:ident; ArrayMut $($other:ident)*) => {
        $data.as_mut_slice().get_disjoint_mut($ranges)
            .map_err(|_| "native call requires disjoint buffers")?
    };
    ($data:expr, $ranges:ident; $head:ident $($other:ident)*) => {
        borrow_buffers!($data, $ranges; $($other)*)
    };
    ($data:expr, $ranges:ident;) => { $ranges.map(|r| &$data[r]) };
}

macro_rules! argument {
    ($vm:ident, $v:ident, $s:ident, i32) => {
        $v.int()?
    };
    ($vm:ident, $v:ident, $s:ident, f32) => {
        $v.float()?
    };
    ($vm:ident, $v:ident, $s:ident, bool) => {{
        let Value::Bool(v) = $v else {
            return Err("expected a boolean");
        };
        v
    }};
    ($vm:ident, $v:ident, $s:ident, str) => {{
        let Value::Text(a, b) = $v else {
            return Err("expected text");
        };
        $vm.program
            .strings
            .get(a as usize..b as usize)
            .ok_or("invalid text handle")?
    }};
    ($vm:ident, $v:ident, $s:ident, Array) => {{
        let input: &[i32] = $s;
        input
    }};
    ($vm:ident, $v:ident, $s:ident, ArrayMut) => {
        $s
    };
}

macro_rules! output {
    ($vm:ident, i32, $result:expr) => {
        Value::Int($result)
    };
    ($vm:ident, f32, $result:expr) => {
        Value::Float($result)
    };
    ($vm:ident, bool, $result:expr) => {
        Value::Bool($result)
    };
    ($vm:ident, str, $result:expr) => {{
        let text = $result;
        $vm.store_text(text.as_ref())?
    }};
    ($vm:ident, unit, $result:expr) => {{
        let () = $result;
        Value::Unit
    }};
}

macro_rules! invoke {
    ($vm:ident, $args:ident, $binding:path, () -> $out:ident) => {
        output!($vm, $out, $binding()?)
    };
    ($vm:ident, $args:ident, $binding:path, ($($id:ident:$ty:ident),+) -> $out:ident) => {{
        // Destructuring also enforces the VM's six-argument limit at build time.
        let [$($id,)+ ..] = $args;
        let spans = [$(span!($vm, $id, $ty)),+];
        let value = {
            let mut buffers = borrow_buffers!($vm.data, spans; $($ty)*).into_iter();
            $(
                let _slot = buffers.next().unwrap();
                let $id = argument!($vm, $id, _slot, $ty);
            )+
            $binding($($id),+)?
        };
        output!($vm, $out, value)
    }};
}

#[cfg(test)]
mod tests {
    use super::super::{FUNCTIONS, Result, Value, Vm, lookup};

    #[test]
    fn every_native_name_resolves_to_its_own_opcode() {
        for f in FUNCTIONS {
            assert!(f.args.len() <= 6);
            assert_eq!(lookup(f.module, f.name), Some(f.op));
            assert!(core::ptr::eq(f.op.signature(), f));
        }
    }

    #[test]
    fn owned_text_results_are_checked_and_copied_into_the_vm() -> Result<()> {
        fn label(n: i32) -> Result<heapless::String<16>> {
            use core::fmt::Write;
            let mut out = heapless::String::new();
            write!(out, "pin {n}").map_err(|_| "label too long")?;
            Ok(out)
        }
        let mut vm = Vm::new();
        let args = [Value::Int(17); 6];
        let text = invoke!(vm, args, label, (n:i32) -> str);
        assert_eq!(vm.text(text), Some("pin 17"));
        Ok(())
    }

    #[test]
    fn adapters_support_no_arguments_text_results_and_mixed_writable_buffers() -> Result<()> {
        fn status() -> Result<&'static str> {
            Ok("active")
        }
        fn pair(
            name: &str,
            a: &mut [i32],
            n: i32,
            b: &mut [i32],
            flag: bool,
            v: f32,
        ) -> Result<f32> {
            assert_eq!(name, "active");
            a[0] = n;
            b[0] = i32::from(flag);
            Ok(v)
        }
        let mut vm = Vm::new();
        let text = invoke!(vm, args, status, () -> str);
        vm.data.extend_from_slice(&[0, 0]).unwrap();
        let args = [
            text,
            Value::Array(0, 1),
            Value::Int(7),
            Value::Array(1, 1),
            Value::Bool(true),
            Value::Float(1.25),
        ];
        let out = invoke!(vm, args, pair,
            (s:str,a:ArrayMut,n:i32,b:ArrayMut,flag:bool,v:f32) -> f32);
        assert_eq!(out, Value::Float(1.25));
        assert_eq!(vm.data.as_slice(), &[7, 1]);
        Ok(())
    }
}
