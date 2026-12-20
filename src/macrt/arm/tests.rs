use super::*;

/// Runs machine code given as instruction words.
fn exec(code: &[u32], args: &[u64]) -> u64 {
    let mut page = vec![0u32; 1024];
    page[..code.len()].copy_from_slice(code);
    let base = page.as_ptr() as usize;
    add_image(base, 4096);
    let r = call(base, args);
    RANGES.write().unwrap().retain(|r| r.0 != base as u64);
    r
}

#[test]
fn arm_adds_and_multiplies() {
    // add x0, x0, x1 ; mul x0, x0, x1 ; ret
    assert_eq!(exec(&[0x8B01_0000, 0x9B01_7C00, 0xD65F_03C0], &[3, 4]), 28);
    // movz x0, #42 ; ret
    assert_eq!(exec(&[0xD280_0540, 0xD65F_03C0], &[]), 42);
}

#[test]
fn arm_loops_and_compares() {
    // sum of 1..=n:  mov x1,#0 ; L: add x1,x1,x0 ; subs x0,x0,#1 ; b.ne L ; mov x0,x1 ; ret
    let code = [0xD280_0001, 0x8B00_0021, 0xF100_0400, 0x54FF_FFC1, 0xAA01_03E0, 0xD65F_03C0];
    assert_eq!(exec(&code, &[100]), 5050);
}

#[test]
fn arm_calls_a_function_of_the_runtime() {
    extern "sysv64" fn triple(a: u64, b: u64, c: u64, d: u64, e: u64, f: u64, g: u64, h: u64) -> u64 {
        a + 2 * b + 3 * c + 4 * d + 5 * e + 6 * f + 7 * g + 8 * h
    }
    // stp x29,x30,[sp,#-16]! ; blr x8 ; ldp x29,x30,[sp],#16 ; ret     with x8 = function
    // x8 cannot be given as an argument, so: mov x9,x0 ; shift the arguments down ; blr x9
    let mut code = vec![0xA9BF_7BFD, 0xAA00_03E9];
    for k in 0..7u32 {
        code.push(0xAA00_03E0 | (k + 1) << 16 | k); // mov xk, x(k+1)
    }
    code.push(0xD280_0107); // movz x7, #8
    code.extend([0xD63F_0120, 0xA8C1_7BFD, 0xD65F_03C0]);
    let r = exec(&code, &[triple as usize as u64, 1, 2, 3, 4, 5, 6, 7]);
    assert_eq!(r, 1 + 4 + 9 + 16 + 25 + 36 + 49 + 64);
}
