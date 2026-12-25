//! Speech to text, on this computer. The recogniser needs some 700 MB of memory, so it lives in a process of its own
//! (`smooth --hear <folder>`), which is there only while somebody talks and for a while after.
//!
//! In: a count and that many samples, 32-bit floats at 16 kHz. Out: `ready`, then a line of JSON for each.
use std::ffi::{c_char, c_void, CStr, CString};
use std::io::{Read, Write};
use std::path::Path;
use windows::core::*;
use windows::Win32::Foundation::{E_FAIL, E_POINTER};
use windows::Win32::System::LibraryLoader::*;

/// What such a process is started with.
pub const FLAG: &str = "--hear";
/// Samples in a second.
pub const RATE: u32 = 16_000;
/// Nobody talks for longer than this in one go.
pub const LONGEST: usize = RATE as usize * 180;

/// What has to be in the folder, with the SHA-256 sums of the versions this was written for. The layout below belongs to
/// exactly this library, sherpa-onnx 2.0.4.
pub const FILES: [(&str, &str); 7] = [
    ("sherpa-onnx-c-api.dll", "7040c4df0b2ef8aceed05e63e5ed97fc23377122b84a6b86798695f879dac57e"),
    ("onnxruntime.dll", "7f66f939a881baf4f46a2216496798edf4a1429878b646d12674aa62f27d8a25"),
    ("encoder.int8.onnx", "d3b34b1c10a55f1346d8d7d9ab20e162ecda65dc128c3eb46cc80580d5e126ec"),
    ("encoder.int8.weights", "20ae5418d9d0a91e0ebe711d1c308dc01b63995aa7e46da42ab2b4e53106e98f"),
    ("decoder.int8.onnx", "0222a86147299d4dee90edf95b6d13827edb42ad8b7c9cf0b2582f030937c0b5"),
    ("joiner.int8.onnx", "cbd02f3696e9944970111fb439d9c3fd365a80374565f13f2b9c7007d253fc98"),
    ("tokens.txt", "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d"),
];

/// `SherpaOnnxOfflineRecognizerConfig`: 640 bytes, of which nearly all belong to other models. Zero stands for the default.
#[repr(C, align(8))]
struct Settings([u8; 640]);
impl Settings {
    fn number(&mut self, at: usize, v: i32) {
        self.0[at..at + 4].copy_from_slice(&v.to_ne_bytes());
    }
    /// The text must outlive its use.
    fn text(&mut self, at: usize, v: &CStr) {
        self.0[at..at + 8].copy_from_slice(&(v.as_ptr() as usize).to_ne_bytes());
    }
}

type Handle = *const c_void;
/// How Windows hands over any function of a library.
type Found = unsafe extern "system" fn() -> isize;
struct Library {
    create: unsafe extern "C" fn(*const Settings) -> Handle,
    stream: unsafe extern "C" fn(Handle) -> Handle,
    accept: unsafe extern "C" fn(Handle, i32, *const f32, i32),
    decode: unsafe extern "C" fn(Handle, Handle),
    json: unsafe extern "C" fn(Handle) -> *const c_char,
    free_json: unsafe extern "C" fn(*const c_char),
    free_stream: unsafe extern "C" fn(Handle),
}
impl Library {
    /// Only for a folder whose files have been checked.
    unsafe fn load(dir: &Path) -> Result<Library> {
        unsafe {
            // What it needs is next to it, or in Windows, and is looked for nowhere else.
            let path = HSTRING::from(dir.join(FILES[0].0).as_os_str());
            let m = LoadLibraryExW(&path, None, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32)?;
            let get = |n: PCSTR| GetProcAddress(m, n).ok_or_else(Error::from_thread);
            // The signatures are those of c-api.h.
            Ok(Library {
                create: std::mem::transmute::<Found, unsafe extern "C" fn(*const Settings) -> Handle>(get(s!("SherpaOnnxCreateOfflineRecognizer"))?),
                stream: std::mem::transmute::<Found, unsafe extern "C" fn(Handle) -> Handle>(get(s!("SherpaOnnxCreateOfflineStream"))?),
                accept: std::mem::transmute::<Found, unsafe extern "C" fn(Handle, i32, *const f32, i32)>(get(s!("SherpaOnnxAcceptWaveformOffline"))?),
                decode: std::mem::transmute::<Found, unsafe extern "C" fn(Handle, Handle)>(get(s!("SherpaOnnxDecodeOfflineStream"))?),
                json: std::mem::transmute::<Found, unsafe extern "C" fn(Handle) -> *const c_char>(get(s!("SherpaOnnxGetOfflineStreamResultAsJson"))?),
                free_json: std::mem::transmute::<Found, unsafe extern "C" fn(*const c_char)>(get(s!("SherpaOnnxDestroyOfflineStreamResultJson"))?),
                free_stream: std::mem::transmute::<Found, unsafe extern "C" fn(Handle)>(get(s!("SherpaOnnxDestroyOfflineStream"))?),
            })
        }
    }
}

/// The whole life of that process.
pub fn serve(dir: &Path) -> Result<()> {
    let wrong = |e: std::io::Error| Error::new(E_FAIL, e.to_string());
    let dir = std::path::absolute(dir).map_err(wrong)?;
    // The names of the files go through a library that may not know every letter of a path, so they are given without one.
    std::env::set_current_dir(&dir).map_err(wrong)?;
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 6);
    unsafe {
        let lib = Library::load(&dir)?;
        let mut s = Settings([0; 640]);
        s.number(0, RATE as i32);
        s.number(4, 80);
        s.text(8, c"encoder.int8.onnx");
        s.text(16, c"decoder.int8.onnx");
        s.text(24, c"joiner.int8.onnx");
        s.text(104, c"tokens.txt");
        s.number(112, threads as i32);
        s.text(120, c"cpu");
        s.text(128, c"nemo_transducer");
        s.text(544, c"greedy_search");
        s.number(552, 4);
        let r = (lib.create)(&s);
        if r.is_null() {
            return Err(E_POINTER.into());
        }
        let (mut input, mut out) = (std::io::stdin().lock(), std::io::stdout().lock());
        let mut say = |t: &str| writeln!(out, "{t}").and_then(|_| out.flush()).map_err(wrong);
        say("ready")?;
        let mut n = [0u8; 4];
        while input.read_exact(&mut n).is_ok() {
            let n = u32::from_le_bytes(n) as usize;
            if n > LONGEST {
                return Err(E_FAIL.into());
            }
            let mut raw = vec![0u8; n * 4];
            input.read_exact(&mut raw).map_err(wrong)?;
            let samples: Vec<f32> = raw.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
            let t = (lib.stream)(r);
            (lib.accept)(t, RATE as i32, samples.as_ptr(), n as i32);
            (lib.decode)(r, t);
            let j = (lib.json)(t);
            let text = if j.is_null() { CString::default() } else { CStr::from_ptr(j).to_owned() };
            (lib.free_json)(j);
            (lib.free_stream)(t);
            say(&text.to_string_lossy().replace(['\r', '\n'], " "))?;
        }
    }
    Ok(())
}
