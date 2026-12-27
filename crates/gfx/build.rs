// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Compiles the HLSL with the compiler that comes with Windows (d3dcompiler_47.dll), so the program carries
//! ready byte code and nothing is compiled while it runs.
use std::{env, ffi::CString, fs, os::raw::{c_char, c_void}, path::Path, ptr};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryA(name: *const c_char) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
}

type Compile = unsafe extern "system" fn(
    *const c_void, usize, *const c_char, *const c_void, *const c_void, *const c_char, *const c_char, u32, u32,
    *mut *mut *mut Blob, *mut *mut *mut Blob) -> i32;

// ID3DBlob: a pointer to its table of functions.
#[repr(C)]
struct Blob {
    query: usize,
    add_ref: usize,
    release: usize,
    pointer: unsafe extern "system" fn(*mut *mut Blob) -> *const u8,
    size: unsafe extern "system" fn(*mut *mut Blob) -> usize,
}

fn bytes(blob: *mut *mut Blob) -> Vec<u8> {
    unsafe {
        if blob.is_null() { return vec![]; }
        let table = &**blob;
        std::slice::from_raw_parts((table.pointer)(blob), (table.size)(blob)).to_vec()
    }
}

fn main() {
    println!("cargo:rerun-if-changed=shaders");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../assets/fonts");
    let compile: Compile = unsafe {
        let module = LoadLibraryA(c"d3dcompiler_47.dll".as_ptr());
        assert!(!module.is_null(), "d3dcompiler_47.dll is missing");
        std::mem::transmute(GetProcAddress(module, c"D3DCompile".as_ptr()))
    };
    let out = env::var("OUT_DIR").unwrap();
    // All four of our own letters or none: in this order, which `font.rs` counts on.
    let fonts = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../assets/fonts");
    let own = ["Zeigarn-Light", "Zeigarn-Bold", "ZeigarnText-Regular", "ZeigarnText-Semibold"].map(|n| fonts.join(n).with_extension("ttf"));
    let list: String = if own.iter().all(|p| p.exists()) { own.iter().map(|p| format!("include_bytes!({:?}), ", p.display().to_string())).collect() } else { String::new() };
    fs::write(Path::new(&out).join("own.rs"), format!("pub const FONTS: &[&[u8]] = &[{list}];\n")).unwrap();
    for (file, entry, target) in [
        ("glass.hlsl", "vs", "vs_5_0"), ("glass.hlsl", "ps", "ps_5_0"),
        ("blur.hlsl", "vs", "vs_5_0"), ("blur.hlsl", "down", "ps_5_0"), ("blur.hlsl", "gauss", "ps_5_0"),
    ] {
        let source = fs::read(Path::new("shaders").join(file)).unwrap();
        let (name, entry_c, target_c) = (CString::new(file).unwrap(), CString::new(entry).unwrap(), CString::new(target).unwrap());
        let (mut code, mut errors) = (ptr::null_mut(), ptr::null_mut());
        const OPTIMIZE: u32 = 1 << 15;
        let result = unsafe {
            compile(source.as_ptr().cast(), source.len(), name.as_ptr(), ptr::null(), ptr::null(), entry_c.as_ptr(), target_c.as_ptr(),
                OPTIMIZE, 0, &mut code, &mut errors)
        };
        if result < 0 { panic!("{file} {entry}: {}", String::from_utf8_lossy(&bytes(errors))); }
        fs::write(Path::new(&out).join(format!("{}_{entry}.cso", file.trim_end_matches(".hlsl"))), bytes(code)).unwrap();
    }
}
