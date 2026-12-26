#![no_std]

#[repr(C)]
struct IoVec {
    data: *const u8,
    len: usize,
}

#[link(wasm_import_module = "wasi_snapshot_preview1")]
extern "C" {
    fn fd_write(fd: u32, vectors: *const IoVec, count: usize, written: *mut usize) -> u32;
}

#[no_mangle]
pub extern "C" fn run_case(left: u32, right: u32) -> u32 {
    let (Ok(left), Ok(right)) = (u8::try_from(left), u8::try_from(right)) else {
        return 28; // WASI EINVAL
    };
    let outcome = left.checked_add(right);
    let mut output = [0; 10];
    let message = match outcome {
        Some(sum) => {
            let digits = [b'0' + sum / 100, b'0' + sum / 10 % 10, b'0' + sum % 10];
            let first_digit = if sum >= 100 {
                0
            } else if sum >= 10 {
                1
            } else {
                2
            };
            let digits = &digits[first_digit..];
            output[..5].copy_from_slice(b"Some(");
            let end = 5 + digits.len();
            output[5..end].copy_from_slice(digits);
            output[end..end + 2].copy_from_slice(b")\n");
            &output[..end + 2]
        }
        None => b"None\n",
    };

    let vector = IoVec {
        data: message.as_ptr(),
        len: message.len(),
    };
    let mut written = 0;
    // The vector, message and result pointer stay valid for this synchronous WASI call.
    unsafe { fd_write(1, &vector, 1, &mut written) }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
