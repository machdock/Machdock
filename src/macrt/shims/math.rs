//! Mathematical functions of libSystem that are rarer: `float` variants, the 80-bit `long double`
//! ones (computed with 64 bits) and a few leftovers.

unsafe extern "C" {
    fn acosh(x: f64) -> f64;
    fn asinh(x: f64) -> f64;
    fn atanh(x: f64) -> f64;
    fn erf(x: f64) -> f64;
    fn erfc(x: f64) -> f64;
    fn tgamma(x: f64) -> f64;
    fn lgamma(x: f64) -> f64;
    fn logb(x: f64) -> f64;
    fn nextafter(x: f64, y: f64) -> f64;
    fn nextafterf(x: f32, y: f32) -> f32;
    fn remquo(x: f64, y: f64, q: *mut i32) -> f64;
    fn remainder(x: f64, y: f64) -> f64;
    fn fdim(x: f64, y: f64) -> f64;
    fn _j0(x: f64) -> f64;
    fn _j1(x: f64) -> f64;
    fn _y0(x: f64) -> f64;
    fn _y1(x: f64) -> f64;
    fn _jn(n: i32, x: f64) -> f64;
    fn _yn(n: i32, x: f64) -> f64;
}
// Every function exists as `name` (f64), `namef` and `namel`.
macro_rules! one {
    ($($d:ident $f:ident $l:ident $li:ident = |$x:ident| $e:expr;)*) => { $(
        #[allow(unused_unsafe, clippy::macro_metavars_in_unsafe)]
        extern "sysv64" fn $d($x: f64) -> f64 {
            // SAFETY: pure functions of the C library.
            unsafe { $e }
        }
        extern "sysv64" fn $f(x: f32) -> f32 {
            $d(x as f64) as f32
        }
        /// The argument is on the stack, the result goes to the x87 stack.
        #[unsafe(naked)]
        unsafe extern "sysv64" fn $l() {
            core::arch::naked_asm!(
                "sub rsp, 24", "fld tbyte ptr [rsp+32]", "fstp qword ptr [rsp]", "movsd xmm0, qword ptr [rsp]",
                "call {f}", "movsd qword ptr [rsp], xmm0", "fld qword ptr [rsp]", "add rsp, 24", "ret", f = sym $d)
        }
    )*
        fn one_arg(n: &str) -> Option<usize> {
            $( if n == stringify!($li) { return Some(crate::macrt::arm::sig::note(file!(), stringify!($d), $d as *const () as usize)); }
               if n.strip_suffix('f') == Some(stringify!($li)) { return Some(crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize)); }
               if n.strip_suffix('l') == Some(stringify!($li)) { return Some(crate::macrt::arm::sig::note(file!(), stringify!($l), $l as *const () as usize)); } )*
            None
        }
    };
}
macro_rules! two {
    ($($d:ident $f:ident $l:ident $li:ident = |$x:ident, $y:ident| $e:expr;)*) => { $(
        #[allow(unused_unsafe, clippy::macro_metavars_in_unsafe)]
        extern "sysv64" fn $d($x: f64, $y: f64) -> f64 {
            // SAFETY: pure functions of the C library.
            unsafe { $e }
        }
        extern "sysv64" fn $f(x: f32, y: f32) -> f32 {
            $d(x as f64, y as f64) as f32
        }
        #[unsafe(naked)]
        unsafe extern "sysv64" fn $l() {
            core::arch::naked_asm!(
                "sub rsp, 24", "fld tbyte ptr [rsp+32]", "fstp qword ptr [rsp]", "movsd xmm0, qword ptr [rsp]",
                "fld tbyte ptr [rsp+48]", "fstp qword ptr [rsp]", "movsd xmm1, qword ptr [rsp]",
                "call {f}", "movsd qword ptr [rsp], xmm0", "fld qword ptr [rsp]", "add rsp, 24", "ret", f = sym $d)
        }
    )*
        fn two_args(n: &str) -> Option<usize> {
            $( if n == stringify!($li) { return Some(crate::macrt::arm::sig::note(file!(), stringify!($d), $d as *const () as usize)); }
               if n.strip_suffix('f') == Some(stringify!($li)) { return Some(crate::macrt::arm::sig::note(file!(), stringify!($f), $f as *const () as usize)); }
               if n.strip_suffix('l') == Some(stringify!($li)) { return Some(crate::macrt::arm::sig::note(file!(), stringify!($l), $l as *const () as usize)); } )*
            None
        }
    };
}
one! {
    d_sin f_sin l_sin sin = |x| x.sin(); d_cos f_cos l_cos cos = |x| x.cos(); d_tan f_tan l_tan tan = |x| x.tan();
    d_asin f_asin l_asin asin = |x| x.asin(); d_acos f_acos l_acos acos = |x| x.acos(); d_atan f_atan l_atan atan = |x| x.atan();
    d_sinh f_sinh l_sinh sinh = |x| x.sinh(); d_cosh f_cosh l_cosh cosh = |x| x.cosh(); d_tanh f_tanh l_tanh tanh = |x| x.tanh();
    d_asinh f_asinh l_asinh asinh = |x| asinh(x); d_acosh f_acosh l_acosh acosh = |x| acosh(x); d_atanh f_atanh l_atanh atanh = |x| atanh(x);
    d_exp f_exp l_exp exp = |x| x.exp(); d_exp2 f_exp2 l_exp2 exp2 = |x| x.exp2(); d_expm1 f_expm1 l_expm1 expm1 = |x| x.exp_m1();
    d_log f_log l_log log = |x| x.ln(); d_log2 f_log2 l_log2 log2 = |x| x.log2(); d_log10 f_log10 l_log10 log10 = |x| x.log10();
    d_log1p f_log1p l_log1p log1p = |x| x.ln_1p(); d_logb f_logb l_logb logb = |x| logb(x);
    d_cbrt f_cbrt l_cbrt cbrt = |x| x.cbrt(); d_sqrt f_sqrt l_sqrt sqrt = |x| x.sqrt(); d_fabs f_fabs l_fabs fabs = |x| x.abs();
    d_floor f_floor l_floor floor = |x| x.floor(); d_ceil f_ceil l_ceil ceil = |x| x.ceil(); d_trunc f_trunc l_trunc trunc = |x| x.trunc();
    d_round f_round l_round round = |x| x.round(); d_rint f_rint l_rint rint = |x| x.round_ties_even(); d_nearbyint f_nearbyint l_nearbyint nearbyint = |x| x.round_ties_even();
    d_erf f_erf l_erf erf = |x| erf(x); d_erfc f_erfc l_erfc erfc = |x| erfc(x); d_tgamma f_tgamma l_tgamma tgamma = |x| tgamma(x); d_lgamma f_lgamma l_lgamma lgamma = |x| lgamma(x);
    d_j0 f_j0 l_j0 j0 = |x| _j0(x); d_j1 f_j1 l_j1 j1 = |x| _j1(x); d_y0 f_y0 l_y0 y0 = |x| _y0(x); d_y1 f_y1 l_y1 y1 = |x| _y1(x);
}
two! {
    d_pow f_pow l_pow pow = |x, y| x.powf(y); d_atan2 f_atan2 l_atan2 atan2 = |x, y| x.atan2(y); d_fmod f_fmod l_fmod fmod = |x, y| x % y;
    d_hypot f_hypot l_hypot hypot = |x, y| x.hypot(y); d_fmax f_fmax l_fmax fmax = |x, y| x.max(y); d_fmin f_fmin l_fmin fmin = |x, y| x.min(y);
    d_fdim f_fdim l_fdim fdim = |x, y| fdim(x, y); d_rem f_rem l_rem remainder = |x, y| remainder(x, y); d_next f_next_wide l_next nextafter = |x, y| nextafter(x, y);
    d_copysign f_copysign l_copysign copysign = |x, y| x.copysign(y);
}
extern "sysv64" fn f_next(x: f32, y: f32) -> f32 {
    // SAFETY: pure function.
    unsafe { nextafterf(x, y) }
}
fn gamma_sign(x: f64, s: *mut i32) {
    if !s.is_null() {
        // SAFETY: out-pointer of the guest.
        unsafe { *s = if x < 0.0 && (x.floor() as i64) % 2 != 0 { -1 } else { 1 } };
    }
}
extern "sysv64" fn lgamma_r(x: f64, s: *mut i32) -> f64 {
    gamma_sign(x, s);
    d_lgamma(x)
}
extern "sysv64" fn lgammaf_r(x: f32, s: *mut i32) -> f32 {
    lgamma_r(x as f64, s) as f32
}
extern "sysv64" fn d_remquo(x: f64, y: f64, q: *mut i32) -> f64 {
    // SAFETY: out-pointer of the guest.
    unsafe { remquo(x, y, q) }
}
extern "sysv64" fn f_remquo(x: f32, y: f32, q: *mut i32) -> f32 {
    d_remquo(x as f64, y as f64, q) as f32
}
extern "sysv64" fn jn(n: i32, x: f64) -> f64 {
    // SAFETY: pure function.
    unsafe { _jn(n, x) }
}
extern "sysv64" fn yn(n: i32, x: f64) -> f64 {
    // SAFETY: pure function.
    unsafe { _yn(n, x) }
}
extern "sysv64" fn fma(x: f64, y: f64, z: f64) -> f64 {
    x.mul_add(y, z)
}
extern "sysv64" fn fmaf(x: f32, y: f32, z: f32) -> f32 {
    x.mul_add(y, z)
}
extern "sysv64" fn nan(_s: *const u8) -> f64 {
    f64::NAN
}
extern "sysv64" fn nanf(_s: *const u8) -> f32 {
    f32::NAN
}

pub fn lookup(n: &str) -> Option<usize> {
    Some(match n {
        "nextafterf" => crate::macrt::arm::sig::note(file!(), stringify!(f_next), f_next as *const () as usize),
        "lgamma_r" => crate::macrt::arm::sig::note(file!(), stringify!(lgamma_r), lgamma_r as *const () as usize),
        "lgammaf_r" => crate::macrt::arm::sig::note(file!(), stringify!(lgammaf_r), lgammaf_r as *const () as usize),
        "remquo" => crate::macrt::arm::sig::note(file!(), stringify!(d_remquo), d_remquo as *const () as usize),
        "remquof" => crate::macrt::arm::sig::note(file!(), stringify!(f_remquo), f_remquo as *const () as usize),
        "jn" => crate::macrt::arm::sig::note(file!(), stringify!(jn), jn as *const () as usize),
        "yn" => crate::macrt::arm::sig::note(file!(), stringify!(yn), yn as *const () as usize),
        "fma" => crate::macrt::arm::sig::note(file!(), stringify!(fma), fma as *const () as usize),
        "fmaf" => crate::macrt::arm::sig::note(file!(), stringify!(fmaf), fmaf as *const () as usize),
        "nan" => crate::macrt::arm::sig::note(file!(), stringify!(nan), nan as *const () as usize),
        "nanf" => crate::macrt::arm::sig::note(file!(), stringify!(nanf), nanf as *const () as usize),
        _ => return one_arg(n).or_else(|| two_args(n)),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn finds_all_variants() {
        for n in ["sinl", "tgammaf", "powl", "hypotl", "log10l", "jn", "erff", "roundl"] {
            assert!(super::lookup(n).is_some(), "{n}");
        }
        assert!(super::lookup("ceilx").is_none());
        assert_eq!(super::f_erf(0.0), 0.0);
    }
}
