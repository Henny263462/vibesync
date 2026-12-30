use crate::jobs::Desk;
use std::cell::RefCell;

thread_local! {
    static DESK: RefCell<Desk> = RefCell::default();
}

#[link(wasm_import_module = "env")]
unsafe extern "C" {
    fn fill(place: *mut u8, len: usize);
}

#[unsafe(no_mangle)]
unsafe extern "Rust" fn __getrandom_v03_custom(place: *mut u8, len: usize) -> Result<(), getrandom::Error> {
    unsafe { fill(place, len) };
    Ok(())
}

#[unsafe(no_mangle)]
pub extern "C" fn take(len: usize) -> *mut u8 {
    Box::into_raw(vec![0_u8; len].into_boxed_slice()).cast()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn give(place: *mut u8, len: usize) {
    let mut data = unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(place, len)) };
    data.fill(0);
    std::hint::black_box(&data);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn run(place: *const u8, len: usize) -> u64 {
    let input = unsafe { std::slice::from_raw_parts(place, len) };
    let out = DESK.with_borrow_mut(|desk| desk.run(input)).into_boxed_slice();
    let len = out.len() as u64;
    (Box::into_raw(out).cast::<u8>() as u64) << 32 | len
}
